//! Stems, as jobs: `POST /v1/audio/stems` takes a track, and `/v1/audio/stems/jobs/:id` says
//! how splitting it is going, hands the stems over one by one and cancels it.
//!
//! Splitting runs on the CPU, so unlike other media jobs it does not borrow the GPU.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

use super::images::{error, read_parts};
use crate::config::MediaConfig;
use crate::server::media::failure::reason;
use crate::server::media::jobs::{CancelOutcome, JobInfo};
use crate::server::media::music::Format;
use crate::server::media::music_clip::MAX_SECONDS;
use crate::server::media::music_loop::Pcm;
use crate::server::media::music_upload::decode;
use crate::server::media::stems_process::{self, StemFiles, LICENSE, MODEL, STEMS};
use crate::server::media::video_convert::Ffmpeg;
use crate::server::media::video_wire::JobState;
use crate::server::AppState;

/// Names the job in what a client is told when it fails (see `failure::reason`).
const WHAT: &str = "splitting the track";

/// What a stems job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct StemsDetails {
    seconds: f64,
    format: Format,
}

/// A request that has been checked.
struct StemsJob {
    track: Pcm,
    format: Format,
}

/// `POST /v1/audio/stems`: a multipart form with the track in `audio`, and optionally `format`.
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let media = &state.base_config.media;
    let Some(ffmpeg) = Ffmpeg::from_config(media).filter(|_| media.music.stems.is_configured())
    else {
        return error(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "splitting music into stems is not configured on this server",
        );
    };
    let job = match read_job(form, &ffmpeg).await {
        Ok(job) => job,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    let details = StemsDetails {
        seconds: seconds_of(&job.track),
        format: job.format,
    };
    let Ok((id, cancel)) = state.stems_jobs.create(details, unix_now()) else {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many stems jobs are waiting; try again when one has finished",
        );
    };
    tracing::info!(job = %id, "stems request");
    let Some(info) = state.stems_jobs.get(&id) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", "job lost");
    };
    tokio::spawn(run(state, id, job, cancel));
    (StatusCode::ACCEPTED, Json(describe(&info))).into_response()
}

async fn read_job(
    form: Result<Multipart, MultipartRejection>,
    ffmpeg: &Ffmpeg,
) -> Result<StemsJob, String> {
    let (file, format) = fields(read_parts(form).await?)?;
    let track = decode(ffmpeg, file).await?;
    let seconds = seconds_of(&track);
    if !(1.0..=MAX_SECONDS).contains(&seconds) {
        return Err(format!(
            "a track must be from 1 to {MAX_SECONDS} seconds long"
        ));
    }
    Ok(StemsJob { track, format })
}

/// The audio file and the format asked for, out of the form's parts.
fn fields(parts: Vec<(String, Bytes)>) -> Result<(Bytes, Format), String> {
    let (mut file, mut format) = (None, None);
    for (name, content) in parts {
        let repeated = match name.as_str() {
            "audio" => file.replace(content).is_some(),
            "format" => {
                let named = match content.as_ref() {
                    b"wav" => Format::Wav,
                    b"ogg" => Format::Ogg,
                    _ => return Err("`format` must be wav or ogg".into()),
                };
                format.replace(named).is_some()
            }
            _ => return Err(format!("unknown field `{name}`; send `audio` and `format`")),
        };
        if repeated {
            return Err(format!("`{name}` was sent twice"));
        }
    }
    let file = file.ok_or("send the track to split as a file, in `audio`")?;
    Ok((file, format.unwrap_or_default()))
}

fn seconds_of(track: &Pcm) -> f64 {
    (track.samples.len() / usize::from(track.channels)) as f64 / f64::from(track.rate)
}

/// `GET /v1/audio/stems/jobs/:id`
pub async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.stems_jobs.get(&id) {
        Some(info) => Json(describe(&info)).into_response(),
        None => unknown(),
    }
}

/// `GET /v1/audio/stems/jobs/:id/content/:stem`
pub async fn content(
    State(state): State<AppState>,
    Path((id, stem)): Path<(String, String)>,
) -> Response {
    let Some(index) = STEMS.iter().position(|name| *name == stem) else {
        return error(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            &format!("no such stem; there are {}", STEMS.join(", ")),
        );
    };
    let Some(info) = state.stems_jobs.get(&id) else {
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
    match state.stems_jobs.result(&id) {
        Some(files) => (
            [
                (header::CONTENT_TYPE, format.content_type().to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{stem}.{}\"", format.name()),
                ),
            ],
            files[index].clone(),
        )
            .into_response(),
        None => error(
            StatusCode::GONE,
            "invalid_request_error",
            "the stems have been removed to make room for newer ones",
        ),
    }
}

/// `POST /v1/audio/stems/jobs/:id/cancel`
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.stems_jobs.cancel(&id) {
        CancelOutcome::Unknown => unknown(),
        CancelOutcome::Finished => error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "the job has finished already",
        ),
        CancelOutcome::Cancelled | CancelOutcome::Requested => match state.stems_jobs.get(&id) {
            Some(info) => (StatusCode::ACCEPTED, Json(describe(&info))).into_response(),
            None => unknown(),
        },
    }
}

fn unknown() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "no such stems job; finished jobs are forgotten after a while",
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn describe(info: &JobInfo<StemsDetails>) -> Value {
    let mut body = json!({
        "id": info.id,
        "object": "audio.stems",
        "model": MODEL,
        "license": LICENSE,
        "status": info.state.as_str(),
        "created": info.created,
        "duration_seconds": info.details.seconds,
        "format": info.details.format.name(),
        "progress": info.progress,
        "error": info.error,
        "poll_url": format!("/v1/audio/stems/jobs/{}", info.id),
    });
    if info.state == JobState::Completed {
        let urls: serde_json::Map<String, Value> = STEMS
            .iter()
            .map(|stem| {
                let url = format!("/v1/audio/stems/jobs/{}/content/{stem}", info.id);
                (stem.to_string(), json!(url))
            })
            .collect();
        body["stems"] = Value::Object(urls);
    }
    body
}

/// See a job through and record how it ended.
async fn run(state: AppState, id: String, job: StemsJob, cancel: Arc<AtomicBool>) {
    let outcome = make(&state.base_config.media, &state, &id, job, &cancel).await;
    let jobs = &state.stems_jobs;
    match outcome {
        Ok(Some(files)) => jobs.finish(&id, JobState::Completed, Some(files), None),
        Ok(None) => jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "stems job failed");
            jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
}

async fn make(
    media: &MediaConfig,
    state: &AppState,
    id: &str,
    job: StemsJob,
    cancel: &AtomicBool,
) -> Result<Option<StemFiles>> {
    let jobs = &state.stems_jobs;
    if !jobs.start(id) {
        return Ok(None);
    }
    let ffmpeg = Ffmpeg::from_config(media).context("ffmpeg is not set up")?;
    let stage = |stage: &str| jobs.progress(id, Some(json!({"stage": stage})));
    stems_process::split(
        &media.music.stems,
        &ffmpeg,
        &job.track,
        job.format,
        cancel,
        stage,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, value: &str) -> (String, Bytes) {
        (name.into(), Bytes::from(value.to_string()))
    }

    fn info(state: JobState) -> JobInfo<StemsDetails> {
        JobInfo {
            id: "stems_1".into(),
            state,
            created: 5,
            progress: None,
            error: None,
            details: StemsDetails {
                seconds: 30.0,
                format: Format::Ogg,
            },
        }
    }

    #[test]
    fn a_completed_job_points_at_each_of_its_stems() {
        let body = describe(&info(JobState::Completed));
        for stem in STEMS {
            assert_eq!(
                body["stems"][stem],
                format!("/v1/audio/stems/jobs/stems_1/content/{stem}")
            );
        }
        assert!(describe(&info(JobState::Running)).get("stems").is_none());
    }

    #[test]
    fn a_file_alone_is_split_into_wavs() {
        let (file, format) = fields(vec![part("audio", "x")]).unwrap();
        assert_eq!((file, format), (Bytes::from("x"), Format::Wav));
    }

    #[test]
    fn ogg_can_be_asked_for() {
        let (_, format) = fields(vec![part("format", "ogg"), part("audio", "x")]).unwrap();
        assert_eq!(format, Format::Ogg);
    }

    #[test]
    fn a_form_without_a_file_or_with_something_else_is_refused() {
        assert!(fields(vec![part("format", "ogg")]).is_err());
        assert!(fields(vec![part("audio", "x"), part("format", "aiff")]).is_err());
        assert!(fields(vec![part("audio", "x"), part("audio", "y")]).is_err());
        assert!(fields(vec![part("audio", "x"), part("prompt", "drums")]).is_err());
    }
}
