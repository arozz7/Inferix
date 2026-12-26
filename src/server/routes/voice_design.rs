//! Voices from a description, as jobs: `POST /v1/audio/voices/design` makes a voice and says a
//! line in it, `POST /v1/audio/voices/speak` says a line in a saved voice, and
//! `/v1/audio/voices/jobs/:id` says how it is going, hands over the sound and cancels the job.
//! Qwen3-TTS takes the GPU as an image job does, and a line takes about four times as long
//! to make as to play.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::error;
use crate::server::media::failure::reason;
use crate::server::media::images::Rejected;
use crate::server::media::jobs::{CancelOutcome, JobInfo};
use crate::server::media::video_wire::JobState;
use crate::server::media::voice_design::{prepare, Kind, Mode, VoiceJob, LICENSE, MODEL};
use crate::server::media::voice_process::{keep, speak};
use crate::server::AppState;

/// Names the job in what a client is told when it fails (see `failure::reason`).
const WHAT: &str = "making the voice";

/// What a voice job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct VoiceDetails {
    /// `design` or `speak`.
    mode: &'static str,
    language: &'static str,
    /// The saved voice that speaks, or that a design is kept as.
    voice: Option<String>,
    characters: usize,
}

impl From<&VoiceJob> for VoiceDetails {
    fn from(job: &VoiceJob) -> Self {
        let (mode, voice) = match &job.mode {
            Mode::Design { save_as, .. } => ("design", save_as.clone()),
            Mode::Clone { voice, .. } => ("speak", Some(voice.clone())),
        };
        Self {
            mode,
            language: job.language,
            voice,
            characters: job.text.chars().count(),
        }
    }
}

/// `POST /v1/audio/voices/design`: JSON with `description` and `input`, and optionally
/// `language`, `seed` and `save_as`.
pub async fn design(State(state): State<AppState>, body: Bytes) -> Response {
    create(state, Kind::Design, body).await
}

/// `POST /v1/audio/voices/speak`: JSON with `voice` and `input`, and optionally `language`
/// and `seed`.
pub async fn speak_line(State(state): State<AppState>, body: Bytes) -> Response {
    create(state, Kind::Speak, body).await
}

async fn create(state: AppState, kind: Kind, body: Bytes) -> Response {
    let config = Arc::clone(&state.base_config);
    let job = match prepare(kind, &body, &config.media) {
        Ok(job) => job,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "voice design is not configured on this server",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    let Ok((id, cancel)) = state.voice_jobs.create((&job).into(), unix_now()) else {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many voice jobs are waiting; try again when one has finished",
        );
    };
    tracing::info!(
        job = %id,
        mode = ?kind,
        language = job.language,
        characters = job.text.chars().count(),
        "voice request"
    );
    let Some(info) = state.voice_jobs.get(&id) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", "job lost");
    };
    // On its own task: the client does not wait, and a client that goes away must not
    // leave the GPU half switched.
    tokio::spawn(run(state, id, job, cancel));
    (StatusCode::ACCEPTED, Json(describe(&info))).into_response()
}

/// `GET /v1/audio/voices/jobs/:id`
pub async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.voice_jobs.get(&id) {
        Some(info) => Json(describe(&info)).into_response(),
        None => unknown(),
    }
}

/// `GET /v1/audio/voices/jobs/:id/content`
pub async fn content(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(info) = state.voice_jobs.get(&id) else {
        return unknown();
    };
    if info.state != JobState::Completed {
        return error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            &format!("the job is {}, not completed", info.state.as_str()),
        );
    }
    match state.voice_jobs.result(&id) {
        Some(sound) => (
            [
                (header::CONTENT_TYPE, "audio/wav".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("inline; filename=\"{id}.wav\""),
                ),
            ],
            sound,
        )
            .into_response(),
        None => error(
            StatusCode::GONE,
            "invalid_request_error",
            "the sound has been removed to make room for newer ones",
        ),
    }
}

/// `POST /v1/audio/voices/jobs/:id/cancel`
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.voice_jobs.cancel(&id) {
        CancelOutcome::Unknown => unknown(),
        CancelOutcome::Finished => error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "the job has finished already",
        ),
        CancelOutcome::Cancelled | CancelOutcome::Requested => match state.voice_jobs.get(&id) {
            Some(info) => (StatusCode::ACCEPTED, Json(describe(&info))).into_response(),
            None => unknown(),
        },
    }
}

fn unknown() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "no such voice job; finished jobs are forgotten after a while",
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// What a client is told about a job. Nothing here names a file.
fn describe(info: &JobInfo<VoiceDetails>) -> Value {
    let details = &info.details;
    let mut body = json!({
        "id": info.id,
        "object": "audio.voice",
        "model": MODEL,
        "license": LICENSE,
        "status": info.state.as_str(),
        "created": info.created,
        "mode": details.mode,
        "language": details.language,
        "voice": details.voice,
        "characters": details.characters,
        "progress": info.progress,
        "error": info.error,
        "poll_url": format!("/v1/audio/voices/jobs/{}", info.id),
    });
    if info.state == JobState::Completed {
        body["content_url"] = json!(format!("/v1/audio/voices/jobs/{}/content", info.id));
    }
    body
}

/// See a job through and record how it ended.
async fn run(state: AppState, id: String, job: VoiceJob, cancel: Arc<AtomicBool>) {
    let outcome = make(&state, &id, &job, &cancel).await;
    let jobs = &state.voice_jobs;
    match outcome {
        Ok(Some(sound)) => jobs.finish(&id, JobState::Completed, Some(sound), None),
        Ok(None) => jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "voice job failed");
            jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
}

async fn make(
    state: &AppState,
    id: &str,
    job: &VoiceJob,
    cancel: &Arc<AtomicBool>,
) -> Result<Option<Bytes>> {
    let jobs = Arc::clone(&state.voice_jobs);
    if !jobs.start(id) || cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let config = Arc::clone(&state.base_config);
    // Holding the GPU as an image job does keeps chat and other jobs off it.
    let model = config
        .media
        .find(None)
        .context("no image model is set up")?
        .clone();
    jobs.progress(id, Some(json!({"stage": "waiting for the GPU"})));
    let (id, job, cancel) = (id.to_string(), job.clone(), Arc::clone(cancel));
    let sound = state
        .gpu
        .run(state, &model, move |_server| {
            async move {
                jobs.progress(&id, Some(json!({"stage": "speaking"})));
                speak(&config.media, &job, &cancel).await.and_then(|made| {
                    if let Some(sound) = &made {
                        keep(&config.media, &job, sound)?;
                    }
                    Ok(made)
                })
            }
            .boxed()
        })
        .await?;
    Ok(sound)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(state: JobState) -> JobInfo<VoiceDetails> {
        JobInfo {
            id: "qtts_1".into(),
            state,
            created: 5,
            progress: Some(json!({"stage": "speaking"})),
            error: None,
            details: VoiceDetails {
                mode: "design",
                language: "Spanish",
                voice: Some("dockworker".into()),
                characters: 40,
            },
        }
    }

    #[test]
    fn a_waiting_job_has_a_poll_url_and_no_content_url() {
        let body = describe(&info(JobState::Queued));

        assert_eq!(body["status"], "queued");
        assert_eq!(body["mode"], "design");
        assert_eq!(body["voice"], "dockworker");
        assert_eq!(body["license"], "Apache-2.0");
        assert_eq!(body["poll_url"], "/v1/audio/voices/jobs/qtts_1");
        assert!(body.get("content_url").is_none());
    }

    #[test]
    fn a_completed_job_points_at_its_sound() {
        let body = describe(&info(JobState::Completed));

        assert_eq!(body["content_url"], "/v1/audio/voices/jobs/qtts_1/content");
    }

    #[test]
    fn a_failed_job_carries_its_message_and_names_no_file() {
        let mut failed = info(JobState::Failed);
        failed.error = Some(reason(&anyhow::anyhow!("strange"), WHAT));
        let text = describe(&failed).to_string();

        assert!(text.contains(&reason(&anyhow::anyhow!("strange"), WHAT)));
        assert!(!text.contains(".wav\""));
    }
}
