//! Video: `POST /v1/video/generations` starts a job, which takes the GPU like an image job
//! does. The client follows it with `GET /v1/video/jobs/{id}` and fetches the clip from
//! `/v1/video/jobs/{id}/content`; `POST /v1/video/jobs/{id}/cancel` stops it.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, random_seed};
use crate::server::media::failure::reason;
use crate::server::media::images::Rejected;
use crate::server::media::jobs::{CancelOutcome, JobInfo};
use crate::server::media::video::{self, VideoFormat, VideoJob};
use crate::server::media::video_continue::{self, Source};
use crate::server::media::video_convert::{in_format, Ffmpeg};
use crate::server::media::video_jobs::VideoDetails;
use crate::server::media::video_run::{drive, Ended, Timing};
use crate::server::media::video_wire::{add_reference, submit_body, JobState};
use crate::server::AppState;

/// How often a running job is asked how far it has got.
const POLL_EVERY: Duration = Duration::from_secs(2);
/// Names the job in what a client is told when it fails (see `failure::reason`).
const WHAT: &str = "video generation";

/// `POST /v1/video/generations`
pub async fn create(State(state): State<AppState>, body: Bytes) -> Response {
    let mut job = match video::prepare(&body, &state.base_config.media, random_seed()) {
        Ok(job) => job,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "video generation is not configured on this server",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    // Taken now: the clip may be gone by the time the GPU is free.
    if let Some(continuation) = &mut job.continuation {
        if let Err((status, message)) =
            video_continue::resolve(&mut continuation.source, &state.video_jobs)
        {
            return error(status, "invalid_request_error", &message);
        }
    }
    let Ok((id, cancel)) = state.video_jobs.create((&job).into(), unix_now()) else {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many video jobs are waiting; try again when one has finished",
        );
    };
    tracing::info!(
        job = %id,
        model = %job.model.name,
        seed = job.seed,
        width = job.width,
        height = job.height,
        frames = job.frames,
        "video request"
    );
    let Some(info) = state.video_jobs.get(&id) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", "job lost");
    };
    // On its own task: the client does not wait, and a client that goes away must not
    // leave the GPU half switched.
    tokio::spawn(run(state, id, job, cancel));
    (StatusCode::ACCEPTED, Json(describe(&info))).into_response()
}

/// `GET /v1/video/jobs/{id}`
pub async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.video_jobs.get(&id) {
        Some(info) => Json(describe(&info)).into_response(),
        None => unknown(),
    }
}

/// `GET /v1/video/jobs/{id}/content`
pub async fn content(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(info) = state.video_jobs.get(&id) else {
        return unknown();
    };
    if info.state != JobState::Completed {
        return error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            &format!("the job is {}, not completed", info.state.as_str()),
        );
    }
    match state.video_jobs.result(&id) {
        Some(clip) => (
            [
                (header::CONTENT_TYPE, info.details.format.mime().to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("inline; filename=\"{id}.{}\"", info.details.format.as_str()),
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

/// `POST /v1/video/jobs/{id}/cancel`
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.video_jobs.cancel(&id) {
        CancelOutcome::Unknown => unknown(),
        CancelOutcome::Finished => error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "the job has finished already",
        ),
        CancelOutcome::Cancelled | CancelOutcome::Requested => match state.video_jobs.get(&id) {
            Some(info) => (StatusCode::ACCEPTED, Json(describe(&info))).into_response(),
            None => unknown(),
        },
    }
}

fn unknown() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "no such video job; finished jobs are forgotten after a while",
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// What a client is told about a job. Nothing here names a file.
pub(crate) fn describe(info: &JobInfo<VideoDetails>) -> Value {
    let mut body = json!({
        "id": info.id,
        "object": "video.generation",
        "model": info.details.model,
        "status": info.state.as_str(),
        "created": info.created,
        "seed": info.details.seed,
        "size": format!("{}x{}", info.details.width, info.details.height),
        "frames": info.details.frames,
        "fps": info.details.fps,
        "format": info.details.format.as_str(),
        "progress": info.progress,
        "error": info.error,
        "poll_url": format!("/v1/video/jobs/{}", info.id),
    });
    if info.state == JobState::Completed {
        body["content_url"] = json!(format!("/v1/video/jobs/{}/content", info.id));
    }
    body
}

/// Run a job on the GPU and record how it ended.
async fn run(state: AppState, id: String, job: VideoJob, cancel: Arc<AtomicBool>) {
    let media = &state.base_config.media;
    let timing = Timing {
        poll_every: POLL_EVERY,
        give_up_after: Duration::from_secs(media.request_timeout_secs),
    };
    let mut body = submit_body(&job);
    let jobs = Arc::clone(&state.video_jobs);
    // Off the GPU: the earlier clip is taken apart before the card is asked for.
    match read_earlier(&state, &id, &job, &cancel, &mut body).await {
        Ok(true) => {}
        Ok(false) => return jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "video job failed");
            return jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
    let outcome = state
        .gpu
        .run(&state, &job.model, |process| {
            let jobs = Arc::clone(&jobs);
            let (id, cancel) = (id.clone(), Arc::clone(&cancel));
            async move {
                let process = process.image()?;
                drive(process, &jobs, &id, &body, &cancel, timing).await
            }
            .boxed()
        })
        .await;
    match outcome {
        Ok(Ended::Clip(clip)) => {
            if job.format == VideoFormat::Ogv {
                jobs.progress(&id, Some(json!({"stage": "converting"})));
            }
            // Off the GPU: only the processor works from here.
            let ffmpeg = Ffmpeg::from_config(media);
            match in_format(ffmpeg.as_ref(), job.format, clip).await {
                Ok(clip) => jobs.finish(&id, JobState::Completed, Some(clip), None),
                Err(error) => {
                    tracing::error!(job = %id, error = %format!("{error:#}"), "video conversion failed");
                    jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
                }
            }
        }
        Ok(Ended::Cancelled) => jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "video job failed");
            jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
}

/// Put the end of the clip being continued into `body`. `false` if the job was cancelled.
async fn read_earlier(
    state: &AppState,
    id: &str,
    job: &VideoJob,
    cancel: &AtomicBool,
    body: &mut Value,
) -> anyhow::Result<bool> {
    let Some(continuation) = &job.continuation else {
        return Ok(true);
    };
    let Source::Upload(clip) = &continuation.source else {
        anyhow::bail!("the clip to continue was not looked up");
    };
    let Some(ffmpeg) = &state.base_config.media.ffmpeg_path else {
        anyhow::bail!("continuing a clip needs ffmpeg_path");
    };
    state
        .video_jobs
        .progress(id, Some(json!({"stage": "reading the earlier clip"})));
    let reference = video_continue::extract(
        ffmpeg,
        clip,
        continuation.frames,
        &job.model.video,
        (job.width, job.height),
        cancel,
    )
    .await?;
    Ok(reference
        .map(|reference| add_reference(body, &reference))
        .is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(state: JobState) -> JobInfo<VideoDetails> {
        JobInfo {
            id: "vid_1".into(),
            state,
            created: 5,
            progress: Some(json!({"stage": "sampling"})),
            error: None,
            details: VideoDetails {
                model: "ltx".into(),
                seed: 9,
                width: 960,
                height: 544,
                frames: 97,
                fps: 24,
                format: VideoFormat::Webm,
            },
        }
    }

    #[test]
    fn a_waiting_job_has_a_poll_url_and_no_content_url() {
        let body = describe(&info(JobState::Queued));

        assert_eq!(body["status"], "queued");
        assert_eq!(body["size"], "960x544");
        assert_eq!(body["poll_url"], "/v1/video/jobs/vid_1");
        assert!(body.get("content_url").is_none());
    }

    #[test]
    fn a_completed_job_points_at_its_clip() {
        let body = describe(&info(JobState::Completed));

        assert_eq!(body["content_url"], "/v1/video/jobs/vid_1/content");
        assert_eq!(body["progress"]["stage"], "sampling");
    }

    #[test]
    fn a_failed_job_carries_its_message() {
        let mut failed = info(JobState::Failed);
        failed.error = Some(reason(&anyhow::anyhow!("strange"), WHAT));

        assert_eq!(
            describe(&failed)["error"],
            reason(&anyhow::anyhow!("strange"), WHAT)
        );
    }
}
