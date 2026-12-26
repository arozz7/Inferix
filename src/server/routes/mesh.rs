//! 3D models, as jobs: `POST /v1/3d/generations` starts one, and `/v1/3d/jobs/:id` says how
//! it is going, hands over the `.glb` and cancels it. A model takes minutes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, random_seed, read_parts};
use crate::server::media::cutout_process::Rembg;
use crate::server::media::failure::reason;
use crate::server::media::images::Rejected;
use crate::server::media::jobs::{CancelOutcome, JobInfo};
use crate::server::media::mesh::{object, prepare, Generator, MeshJob, MeshOptions, Source};
use crate::server::media::mesh_check::{best_of, Attempts, Finished, Plan};
use crate::server::media::mesh_check_process::Checker;
use crate::server::media::mesh_process::{Made, Maker};
use crate::server::media::video_wire::JobState;
use crate::server::AppState;

/// Names the job in what a client is told when it fails (see `failure::reason`).
const WHAT: &str = "3D generation";

/// What a 3D job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct MeshDetails {
    model: &'static str,
    seed: i64,
    /// What came of the job, once a model has been kept.
    outcome: Option<Outcome>,
}

#[derive(Debug, Clone)]
struct Outcome {
    /// The seed the kept model was made with, which a retry changes.
    model_seed: i64,
    score: Option<f32>,
    attempts: u32,
}

/// `POST /v1/3d/generations`
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let parts = match read_parts(form).await {
        Ok(parts) => parts,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    // Turning a large photograph upright takes a while.
    let config = Arc::clone(&state.base_config);
    let seed = random_seed();
    let checked = tokio::task::spawn_blocking(move || prepare(parts, &config.media, seed)).await;
    let job = match checked {
        Ok(Ok(job)) => job,
        Ok(Err(Rejected::NotConfigured)) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "3D generation is not configured on this server",
            )
        }
        Ok(Err(Rejected::Invalid(message))) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
        Err(e) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "api_error",
                &e.to_string(),
            )
        }
    };
    let details = MeshDetails {
        model: job.generator.name(),
        seed: job.seed,
        outcome: None,
    };
    let Ok((id, cancel)) = state.mesh_jobs.create(details, unix_now()) else {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many 3D jobs are waiting; try again when one has finished",
        );
    };
    tracing::info!(
        job = %id,
        model = job.generator.name(),
        seed = job.seed,
        options = ?job.options,
        "3D request"
    );
    let Some(info) = state.mesh_jobs.get(&id) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", "job lost");
    };
    tokio::spawn(run(state, id, job, cancel));
    (StatusCode::ACCEPTED, Json(describe(&info))).into_response()
}

/// `GET /v1/3d/jobs/:id`
pub async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.mesh_jobs.get(&id) {
        Some(info) => Json(describe(&info)).into_response(),
        None => unknown(),
    }
}

/// `GET /v1/3d/jobs/:id/content`
pub async fn content(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(info) = state.mesh_jobs.get(&id) else {
        return unknown();
    };
    if info.state != JobState::Completed {
        return error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            &format!("the job is {}, not completed", info.state.as_str()),
        );
    }
    match state.mesh_jobs.result(&id) {
        Some(model) => (
            [
                (header::CONTENT_TYPE, "model/gltf-binary".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{id}.glb\""),
                ),
            ],
            model,
        )
            .into_response(),
        None => error(
            StatusCode::GONE,
            "invalid_request_error",
            "the model has been removed to make room for newer ones",
        ),
    }
}

/// `POST /v1/3d/jobs/:id/cancel`
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.mesh_jobs.cancel(&id) {
        CancelOutcome::Unknown => unknown(),
        CancelOutcome::Finished => error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "the job has finished already",
        ),
        CancelOutcome::Cancelled | CancelOutcome::Requested => match state.mesh_jobs.get(&id) {
            Some(info) => (StatusCode::ACCEPTED, Json(describe(&info))).into_response(),
            None => unknown(),
        },
    }
}

fn unknown() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "no such 3D job; finished jobs are forgotten after a while",
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn describe(info: &JobInfo<MeshDetails>) -> Value {
    let mut body = json!({
        "id": info.id,
        "object": "3d.generation",
        "model": info.details.model,
        "status": info.state.as_str(),
        "created": info.created,
        "seed": info.details.seed,
        "format": "glb",
        "progress": info.progress,
        "error": info.error,
        "poll_url": format!("/v1/3d/jobs/{}", info.id),
    });
    if let Some(outcome) = &info.details.outcome {
        body["model_seed"] = json!(outcome.model_seed);
        body["attempts"] = json!(outcome.attempts);
        body["match"] = json!(outcome
            .score
            .map(|s| (f64::from(s) * 100.0).round() / 100.0));
    }
    if info.state == JobState::Completed {
        body["content_url"] = json!(format!("/v1/3d/jobs/{}/content", info.id));
    }
    body
}

/// See a job through and record how it ended.
async fn run(state: AppState, id: String, job: MeshJob, cancel: Arc<AtomicBool>) {
    let outcome = make(&state, &id, job, &cancel).await;
    let jobs = &state.mesh_jobs;
    match outcome {
        Ok(Finished::Kept(kept)) => {
            jobs.update(&id, |details| {
                details.outcome = Some(Outcome {
                    model_seed: kept.seed,
                    score: kept.score,
                    attempts: kept.attempts,
                });
            });
            jobs.finish(&id, JobState::Completed, Some(kept.model), None);
        }
        Ok(Finished::Cancelled) => jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "3D job failed");
            jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
}

/// The generator and the checker, for one job's picture and settings.
struct OnePicture {
    maker: Maker,
    checker: Option<Checker>,
    picture: Bytes,
    options: MeshOptions,
    cancel: Arc<AtomicBool>,
}

impl Attempts for OnePicture {
    async fn make(&self, seed: i64) -> Result<Made> {
        let picture = self.picture.clone();
        self.maker
            .make(picture, &self.options, seed, &self.cancel)
            .await
    }

    async fn score(&self, model: &Bytes) -> Result<Option<f32>> {
        match &self.checker {
            Some(checker) => checker.score(&self.picture, model).await.map(Some),
            None => Ok(None),
        }
    }
}

async fn make(
    state: &AppState,
    id: &str,
    job: MeshJob,
    cancel: &Arc<AtomicBool>,
) -> Result<Finished> {
    let jobs = Arc::clone(&state.mesh_jobs);
    if !jobs.start(id) {
        return Ok(Finished::Cancelled);
    }
    let media = &state.base_config.media;
    let maker =
        Maker::from_config(job.generator, &media.mesh).context("3D generation is not set up")?;
    let picture = match job.source {
        Source::Prompt(image) => {
            jobs.progress(id, Some(json!({"stage": "drawing the picture"})));
            let reply = super::images::run(state.clone(), *image).await?;
            picture_in(&reply)?
        }
        Source::Picture { picture, cut_out } => {
            jobs.progress(id, Some(json!({"stage": "removing the background"})));
            let cutter = Rembg::from_config(&media.background);
            object(cutter.as_ref(), picture, cut_out)
                .await
                .context("the background could not be removed")?
        }
    };
    if cancel.load(Ordering::SeqCst) {
        return Ok(Finished::Cancelled);
    }
    jobs.progress(id, Some(json!({"stage": "waiting for the GPU"})));
    // Holding the GPU as an image job does keeps chat and other jobs off it.
    let model = media.find(None).context("no image model is set up")?;
    let id = id.to_string();
    let plan = Plan {
        attempts: job.attempts,
        seed: job.seed,
        min_match: media.mesh.check.min_match,
    };
    // A model without a texture has nothing to compare with a picture.
    let untextured = job.generator == Generator::TripoSr && job.options.texture == 0;
    let work = OnePicture {
        maker,
        checker: Checker::from_config(media).filter(|_| !untextured),
        picture,
        options: job.options,
        cancel: Arc::clone(cancel),
    };
    state
        .gpu
        .run(state, model, |_server| {
            async move {
                let stage = |stage: &str| jobs.progress(&id, Some(json!({"stage": stage})));
                best_of(&work, plan, &work.cancel, random_seed, stage).await
            }
            .boxed()
        })
        .await
}

/// The first picture of an image reply.
fn picture_in(reply: &Value) -> Result<Bytes> {
    let encoded = reply["data"][0]["b64_json"]
        .as_str()
        .context("the image model sent no picture")?;
    let picture = base64::engine::general_purpose::STANDARD.decode(encoded)?;
    Ok(picture.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(state: JobState) -> JobInfo<MeshDetails> {
        JobInfo {
            id: "mesh_1".into(),
            state,
            created: 5,
            progress: None,
            error: None,
            details: MeshDetails {
                model: "trellis2",
                seed: 9,
                outcome: None,
            },
        }
    }

    #[test]
    fn a_waiting_job_has_a_poll_url_and_no_content_url() {
        let body = describe(&info(JobState::Queued));

        assert_eq!(body["status"], "queued");
        assert_eq!(body["poll_url"], "/v1/3d/jobs/mesh_1");
        assert!(body.get("content_url").is_none());
    }

    #[test]
    fn a_retried_job_names_the_seed_that_made_its_model() {
        let mut retried = info(JobState::Completed);
        retried.details.outcome = Some(Outcome {
            model_seed: 7,
            score: Some(0.8123),
            attempts: 2,
        });

        let body = describe(&retried);

        assert_eq!((&body["seed"], &body["model_seed"]), (&json!(9), &json!(7)));
        assert_eq!(
            (&body["match"], &body["attempts"]),
            (&json!(0.81), &json!(2))
        );
    }

    #[test]
    fn a_completed_job_points_at_its_model() {
        let body = describe(&info(JobState::Completed));

        assert_eq!(body["content_url"], "/v1/3d/jobs/mesh_1/content");
        assert_eq!(body["model"], "trellis2");
    }
}
