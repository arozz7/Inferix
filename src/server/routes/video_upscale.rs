//! Sharper, larger video, as jobs: `POST /v1/video/upscale` takes a clip, and
//! `/v1/video/upscale/jobs/:id` says how it is going, hands over the new clip and cancels the
//! job. SeedVR2 takes the GPU as an image job does, and a clip takes minutes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, read_parts};
use crate::server::media::failure::reason;
use crate::server::media::jobs::{CancelOutcome, JobInfo};
use crate::server::media::video::VideoFormat;
use crate::server::media::video_upscale::{
    plan, read_form, Container, Model, VideoUpscaleJob, LICENSE,
};
use crate::server::media::video_upscale_process::{prepare, upscale, Folder};
use crate::server::media::video_wire::JobState;
use crate::server::AppState;

/// Names the job in what a client is told when it fails (see `failure::reason`).
const WHAT: &str = "video upscaling";

/// What an upscaling job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct VideoUpscaleDetails {
    model: &'static str,
    seed: i64,
    /// The short side of the result.
    resolution: u32,
    source_width: u32,
    source_height: u32,
    seconds: f64,
    format: VideoFormat,
}

impl From<&VideoUpscaleJob> for VideoUpscaleDetails {
    fn from(job: &VideoUpscaleJob) -> Self {
        Self {
            model: job.model.name(),
            seed: job.seed,
            resolution: job.resolution,
            source_width: job.source.width,
            source_height: job.source.height,
            seconds: job.source.seconds,
            format: job.format,
        }
    }
}

fn bad_request(message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, "invalid_request_error", message)
}

/// `POST /v1/video/upscale`: a multipart form with the clip in `video`, and optionally
/// `resolution`, `model`, `format` and `seed`.
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let media = &state.base_config.media;
    let (Some(ffmpeg), Some(_)) = (media.ffmpeg_path.as_deref(), media.find(None)) else {
        return not_configured();
    };
    if Model::available(&media.video_upscale).is_empty() {
        return not_configured();
    }
    let (clip, settings) = match read_parts(form).await.and_then(read_form) {
        Ok(read) => read,
        Err(message) => return bad_request(&message),
    };
    let Some(container) = Container::of(&clip) else {
        return bad_request("a clip must be an mp4, webm or ogv file");
    };
    let folder = match Folder::new().await {
        Ok(folder) => folder,
        Err(e) => {
            tracing::error!(error = %format!("{e:#}"), "video upscale folder not made");
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "api_error",
                &reason(&e, WHAT),
            );
        }
    };
    let info = match prepare(ffmpeg, &folder, &clip, container).await {
        Ok(info) => info,
        Err(e) => {
            tracing::warn!(error = %format!("{e:#}"), "a clip could not be read");
            return bad_request("the clip could not be read as a video");
        }
    };
    let job = match plan(settings, info, &media.video_upscale) {
        Ok(job) => job,
        Err(message) => return bad_request(&message),
    };
    let Ok((id, cancel)) = state.video_upscale_jobs.create((&job).into(), unix_now()) else {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many video upscaling jobs are waiting; try again when one has finished",
        );
    };
    tracing::info!(
        job = %id,
        model = job.model.name(),
        seed = job.seed,
        resolution = job.resolution,
        seconds = job.source.seconds,
        "video upscale request"
    );
    let Some(info) = state.video_upscale_jobs.get(&id) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", "job lost");
    };
    // On its own task: the client does not wait, and a client that goes away must not
    // leave the GPU half switched.
    tokio::spawn(run(state, id, job, folder, cancel));
    (StatusCode::ACCEPTED, Json(describe(&info))).into_response()
}

fn not_configured() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "video upscaling is not configured on this server",
    )
}

/// `GET /v1/video/upscale/jobs/:id`
pub async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.video_upscale_jobs.get(&id) {
        Some(info) => Json(describe(&info)).into_response(),
        None => unknown(),
    }
}

/// `GET /v1/video/upscale/jobs/:id/content`
pub async fn content(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(info) = state.video_upscale_jobs.get(&id) else {
        return unknown();
    };
    if info.state != JobState::Completed {
        return error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            &format!("the job is {}, not completed", info.state.as_str()),
        );
    }
    let format = info.details.format;
    match state.video_upscale_jobs.result(&id) {
        Some(clip) => (
            [
                (header::CONTENT_TYPE, format.mime().to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("inline; filename=\"{id}.{}\"", format.as_str()),
                ),
            ],
            clip,
        )
            .into_response(),
        None => error(
            StatusCode::GONE,
            "invalid_request_error",
            "the clip has been removed to make room for newer ones",
        ),
    }
}

/// `POST /v1/video/upscale/jobs/:id/cancel`
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.video_upscale_jobs.cancel(&id) {
        CancelOutcome::Unknown => unknown(),
        CancelOutcome::Finished => error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "the job has finished already",
        ),
        CancelOutcome::Cancelled | CancelOutcome::Requested => {
            match state.video_upscale_jobs.get(&id) {
                Some(info) => (StatusCode::ACCEPTED, Json(describe(&info))).into_response(),
                None => unknown(),
            }
        }
    }
}

fn unknown() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "no such video upscaling job; finished jobs are forgotten after a while",
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// What a client is told about a job. Nothing here names a file.
fn describe(info: &JobInfo<VideoUpscaleDetails>) -> Value {
    let details = &info.details;
    let mut body = json!({
        "id": info.id,
        "object": "video.upscale",
        "model": details.model,
        "license": LICENSE,
        "status": info.state.as_str(),
        "created": info.created,
        "seed": details.seed,
        "source_size": format!("{}x{}", details.source_width, details.source_height),
        "duration_seconds": details.seconds,
        "resolution": details.resolution,
        "format": details.format.as_str(),
        "progress": info.progress,
        "error": info.error,
        "poll_url": format!("/v1/video/upscale/jobs/{}", info.id),
    });
    if info.state == JobState::Completed {
        body["content_url"] = json!(format!("/v1/video/upscale/jobs/{}/content", info.id));
    }
    body
}

/// See a job through and record how it ended.
async fn run(
    state: AppState,
    id: String,
    job: VideoUpscaleJob,
    folder: Folder,
    cancel: Arc<AtomicBool>,
) {
    let outcome = make(&state, &id, &job, folder, &cancel).await;
    let jobs = &state.video_upscale_jobs;
    match outcome {
        Ok(Some(clip)) => jobs.finish(&id, JobState::Completed, Some(clip), None),
        Ok(None) => jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "video upscale job failed");
            jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
}

async fn make(
    state: &AppState,
    id: &str,
    job: &VideoUpscaleJob,
    folder: Folder,
    cancel: &Arc<AtomicBool>,
) -> Result<Option<axum::body::Bytes>> {
    let jobs = Arc::clone(&state.video_upscale_jobs);
    if !jobs.start(id) {
        return Ok(None);
    }
    if cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let media = &state.base_config.media;
    let ffmpeg = media.ffmpeg_path.clone().context("ffmpeg is not set up")?;
    // Holding the GPU as an image job does keeps chat and other jobs off it.
    let model = media.find(None).context("no image model is set up")?;
    jobs.progress(id, Some(json!({"stage": "waiting for the GPU"})));
    let (config, quality) = (media.video_upscale.clone(), media.theora_quality);
    let (id, job, cancel) = (id.to_string(), job.clone(), Arc::clone(cancel));
    state
        .gpu
        .run(state, model, move |_server| {
            async move {
                let stage = |stage: &str| jobs.progress(&id, Some(json!({"stage": stage})));
                upscale(&config, &ffmpeg, quality, &folder, &job, &cancel, stage).await
            }
            .boxed()
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(state: JobState) -> JobInfo<VideoUpscaleDetails> {
        JobInfo {
            id: "vup_1".into(),
            state,
            created: 5,
            progress: Some(json!({"stage": "upscaling"})),
            error: None,
            details: VideoUpscaleDetails {
                model: "seedvr2-3b",
                seed: 42,
                resolution: 960,
                source_width: 864,
                source_height: 480,
                seconds: 4.0,
                format: VideoFormat::Webm,
            },
        }
    }

    #[test]
    fn a_waiting_job_has_a_poll_url_and_no_content_url() {
        let body = describe(&info(JobState::Queued));

        assert_eq!(body["status"], "queued");
        assert_eq!(body["source_size"], "864x480");
        assert_eq!(body["resolution"], 960);
        assert_eq!(body["license"], "Apache-2.0");
        assert_eq!(body["poll_url"], "/v1/video/upscale/jobs/vup_1");
        assert!(body.get("content_url").is_none());
    }

    #[test]
    fn a_completed_job_points_at_its_clip() {
        let body = describe(&info(JobState::Completed));

        assert_eq!(body["content_url"], "/v1/video/upscale/jobs/vup_1/content");
        assert_eq!(body["progress"]["stage"], "upscaling");
    }

    #[test]
    fn a_failed_job_carries_its_message_and_names_no_file() {
        let mut failed = info(JobState::Failed);
        failed.error = Some(reason(&anyhow::anyhow!("strange"), WHAT));
        let text = describe(&failed).to_string();

        assert_eq!(
            describe(&failed)["error"],
            reason(&anyhow::anyhow!("strange"), WHAT)
        );
        assert!(!text.contains("inferix-restore"));
    }
}
