//! Music, as jobs: `POST /v1/audio/music` starts a track, and `/v1/audio/music/jobs/:id` says
//! how it is going, hands the track over and cancels it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Path, Request, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, random_seed};
use super::music_upload::read_request;
use crate::config::SFX_MODEL;
use crate::server::media::failure::reason;
use crate::server::media::images::Rejected;
use crate::server::media::jobs::{CancelOutcome, JobInfo};
use crate::server::media::media_process::music_holder;
use crate::server::media::music::{prepare, prepare_with_clips, Engine, Format, MusicJob};
use crate::server::media::music_loop;
use crate::server::media::music_meta::Meta;
use crate::server::media::music_perform::{self, Performance};
use crate::server::media::music_planner::Planner;
use crate::server::media::music_process::{self, Made};
use crate::server::media::music_upload::decode;
use crate::server::media::music_wav::{self, Finish};
use crate::server::media::video_convert::Ffmpeg;
use crate::server::media::video_wire::JobState;
use crate::server::AppState;

/// Names the job in what a client is told when it fails (see `failure::reason`).
const WHAT: &str = "music generation";

/// What a music job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct MusicDetails {
    engine: Engine,
    /// The seed of the track, which Stable Audio changes when a first try is silent.
    seed: i64,
    seconds: f64,
    format: Format,
    loops: bool,
    /// How the job works from the client's clips, if it does.
    mode: Option<&'static str>,
    /// What the client fixed: the tempo (or its style's), time signature, key, and the style.
    meta: Meta,
    planner: Planner,
    /// The guidance of the renderer, for the jobs that take one.
    guidance: Option<f64>,
    style: Option<&'static str>,
    finish: Finish,
    perform: Option<Performance>,
}

/// `POST /v1/audio/music`: JSON, or a multipart form when there are clips to work from.
pub async fn create(State(state): State<AppState>, request: Request) -> Response {
    let media = &state.base_config.media;
    let content_type = request.headers().get(header::CONTENT_TYPE);
    let is_form = content_type.is_some_and(|value| {
        value
            .as_bytes()
            .to_ascii_lowercase()
            .starts_with(b"multipart/form-data")
    });
    let prepared = if is_form {
        let form = Multipart::from_request(request, &()).await;
        match read_request(form, media).await {
            Ok((fields, clips)) => prepare_with_clips(&fields, clips, media, random_seed()),
            Err(rejected) => Err(rejected),
        }
    } else {
        match Bytes::from_request(request, &()).await {
            Ok(body) => prepare(&body, media, random_seed()),
            Err(rejection) => return rejection.into_response(),
        }
    };
    let job = match prepared {
        Ok(job) => job,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "music generation is not configured on this server",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    start(state, job)
}

/// `POST /v1/audio/perform`: a guide track, played again as a real instrument. The job is a
/// music job, followed and fetched at `/v1/audio/music/jobs/:id`.
pub async fn perform(State(state): State<AppState>, request: Request) -> Response {
    let body = match Bytes::from_request(request, &()).await {
        Ok(body) => body,
        Err(rejection) => return rejection.into_response(),
    };
    // A guide of ten minutes is a moment's arithmetic, but not one for the async threads.
    let config = Arc::clone(&state.base_config);
    let seed = random_seed();
    let checked =
        tokio::task::spawn_blocking(move || music_perform::check(&body, &config.media, seed)).await;
    let Ok(checked) = checked else {
        return error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            "the guide could not be checked",
        );
    };
    let checked = match checked {
        Ok(checked) => checked,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "playing a guide needs `ace-step-xl` and ffmpeg, which are not set up here",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    let Some(ffmpeg) = Ffmpeg::from_config(&state.base_config.media) else {
        return error(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "ffmpeg is not set up",
        );
    };
    match decode(&ffmpeg, checked.guide.clone()).await {
        Ok(decoded) => start(state, checked.into_job(decoded)),
        Err(message) => error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    }
}

/// Queue a checked job and tell the client where to follow it.
fn start(state: AppState, job: MusicJob) -> Response {
    let details = MusicDetails {
        engine: job.engine,
        seed: job.seed,
        seconds: job.seconds,
        format: job.format,
        loops: job.loops,
        mode: job.clips.as_ref().map(|clips| clips.mode.name()),
        meta: job.meta.clone(),
        planner: job.planner,
        guidance: job.guidance,
        style: job.style,
        finish: job.finish,
        perform: job.perform,
    };
    let Ok((id, cancel)) = state.music_jobs.create(details, unix_now()) else {
        return error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limit_error",
            "too many music jobs are waiting; try again when one has finished",
        );
    };
    tracing::info!(
        job = %id,
        model = job.engine.name(),
        seed = job.seed,
        seconds = job.seconds,
        "music request"
    );
    let Some(info) = state.music_jobs.get(&id) else {
        return error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", "job lost");
    };
    tokio::spawn(run(state, id, job, cancel));
    (StatusCode::ACCEPTED, Json(describe(&info))).into_response()
}

/// `GET /v1/audio/music/jobs/:id`
pub async fn status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.music_jobs.get(&id) {
        Some(info) => Json(describe(&info)).into_response(),
        None => unknown(),
    }
}

/// `GET /v1/audio/music/jobs/:id/content`
pub async fn content(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(info) = state.music_jobs.get(&id) else {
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
    match state.music_jobs.result(&id) {
        Some(track) => (
            [
                (header::CONTENT_TYPE, format.content_type().to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{id}.{}\"", format.name()),
                ),
            ],
            track,
        )
            .into_response(),
        None => error(
            StatusCode::GONE,
            "invalid_request_error",
            "the track has been removed to make room for newer ones",
        ),
    }
}

/// `POST /v1/audio/music/jobs/:id/cancel`
pub async fn cancel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.music_jobs.cancel(&id) {
        CancelOutcome::Unknown => unknown(),
        CancelOutcome::Finished => error(
            StatusCode::CONFLICT,
            "invalid_request_error",
            "the job has finished already",
        ),
        CancelOutcome::Cancelled | CancelOutcome::Requested => match state.music_jobs.get(&id) {
            Some(info) => (StatusCode::ACCEPTED, Json(describe(&info))).into_response(),
            None => unknown(),
        },
    }
}

fn unknown() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "no such music job; finished jobs are forgotten after a while",
    )
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn describe(info: &JobInfo<MusicDetails>) -> Value {
    let details = &info.details;
    let mut body = json!({
        "id": info.id,
        "object": "music.generation",
        "model": details.engine.name(),
        "license": details.engine.license(),
        "commercial_use": details.engine.commercial_use(),
        "status": info.state.as_str(),
        "created": info.created,
        "seed": details.seed,
        "duration_seconds": details.seconds,
        "format": details.format.name(),
        "loop": details.loops,
        "mode": details.mode,
        // Set for a guide played again.
        "strength": details.perform.map(|perform| perform.strength),
        "sample_rate": details.perform.map(|perform| perform.fit.rate),
        "bpm": details.meta.bpm,
        "time_signature": details.meta.time_signature,
        "keyscale": details.meta.keyscale,
        "style": details.style,
        "planner": details.planner.size.name(),
        "temperature": details.planner.temperature,
        "guidance": details.guidance,
        "bit_depth": details.finish.depth.bits(),
        "peak_dbfs": details.finish.peak_dbfs,
        "progress": info.progress,
        "error": info.error,
        "poll_url": format!("/v1/audio/music/jobs/{}", info.id),
    });
    if info.state == JobState::Completed {
        body["content_url"] = json!(format!("/v1/audio/music/jobs/{}/content", info.id));
    }
    body
}

/// See a job through and record how it ended.
async fn run(state: AppState, id: String, job: MusicJob, cancel: Arc<AtomicBool>) {
    let outcome = make(&state, &id, job, &cancel).await;
    let jobs = &state.music_jobs;
    match outcome {
        Ok(Made::Track(track)) => jobs.finish(&id, JobState::Completed, Some(track), None),
        Ok(Made::Cancelled) => jobs.finish(&id, JobState::Cancelled, None, None),
        Err(error) => {
            tracing::error!(job = %id, error = %format!("{error:#}"), "music job failed");
            jobs.finish(&id, JobState::Failed, None, Some(reason(&error, WHAT)));
        }
    }
}

async fn make(state: &AppState, id: &str, job: MusicJob, cancel: &Arc<AtomicBool>) -> Result<Made> {
    let jobs = &state.music_jobs;
    if !jobs.start(id) {
        return Ok(Made::Cancelled);
    }
    jobs.progress(id, Some(json!({"stage": "waiting for the GPU"})));
    let perform = job.perform;
    let made = match job.engine {
        Engine::StableAudio => with_sound_worker(state, id, &job, cancel).await?,
        _ => as_program(state, id, job.clone(), cancel).await?,
    };
    let made = match made {
        Made::Track(wav) if job.loops => {
            jobs.progress(id, Some(json!({"stage": "making the loop"})));
            let seconds = job.seconds;
            // Ten minutes of audio is a moment's arithmetic, but not one for the async threads.
            let float = job.finish.is_needed();
            let cut =
                tokio::task::spawn_blocking(move || music_loop::as_loop(&wav, seconds, float));
            Made::Track(cut.await??)
        }
        made => made,
    };
    let made = match made {
        Made::Track(wav) if job.finish.is_needed() => {
            jobs.progress(id, Some(json!({"stage": "setting the level"})));
            let how = job.finish;
            let done = tokio::task::spawn_blocking(move || music_wav::finish(&wav, how));
            Made::Track(done.await?.map_err(anyhow::Error::msg)?.into())
        }
        made => made,
    };
    let made = match (made, perform) {
        (Made::Track(wav), Some(performance)) => {
            jobs.progress(id, Some(json!({"stage": "fitting it to the guide"})));
            let ffmpeg =
                Ffmpeg::from_config(&state.base_config.media).context("ffmpeg is not set up")?;
            Made::Track(music_perform::deliver(&ffmpeg, wav, performance.fit).await?)
        }
        (made, _) => made,
    };
    match (made, job.format) {
        (Made::Track(wav), Format::Ogg) => {
            jobs.progress(id, Some(json!({"stage": "encoding"})));
            let ffmpeg =
                Ffmpeg::from_config(&state.base_config.media).context("ffmpeg is not set up")?;
            Ok(Made::Track(ffmpeg.to_ogg_audio(wav).await?))
        }
        (made, _) => Ok(made),
    }
}

async fn as_program(
    state: &AppState,
    id: &str,
    job: MusicJob,
    cancel: &Arc<AtomicBool>,
) -> Result<Made> {
    let jobs = Arc::clone(&state.music_jobs);
    let config = Arc::clone(&state.base_config);
    let (id, cancel) = (id.to_string(), Arc::clone(cancel));
    state
        .gpu
        .run(state, &music_holder(), |_holder| {
            async move {
                let stage = |stage: &str| jobs.progress(&id, Some(json!({"stage": stage})));
                music_process::make(&config.media.music, &job, &cancel, stage).await
            }
            .boxed()
        })
        .await
}

/// Stable Audio Open makes music in the worker that makes its sound effects.
async fn with_sound_worker(
    state: &AppState,
    id: &str,
    job: &MusicJob,
    cancel: &Arc<AtomicBool>,
) -> Result<Made> {
    let sfx = &state.base_config.media.sfx;
    let timeout = Duration::from_secs(sfx.request_timeout_secs);
    let body = json!({
        "prompt": job.prompt,
        "negative_prompt": "",
        "duration_seconds": job.generated_seconds(),
        "steps": sfx.default_steps,
        "seed": job.seed,
    });
    let jobs = Arc::clone(&state.music_jobs);
    let (job_id, flag) = (id.to_string(), Arc::clone(cancel));
    let clip = state
        .gpu
        .run(state, &sfx.model(SFX_MODEL), |process| {
            async move {
                if flag.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                jobs.progress(&job_id, Some(json!({"stage": "making the track"})));
                process.sound()?.generate(&body, timeout).await.map(Some)
            }
            .boxed()
        })
        .await?;
    // The worker cannot be interrupted, so a cancelled track is dropped when it is done.
    let Some(clip) = clip.filter(|_| !cancel.load(Ordering::SeqCst)) else {
        return Ok(Made::Cancelled);
    };
    if let Some(seed) = clip.seed {
        state.music_jobs.update(id, |details| details.seed = seed);
    }
    Ok(Made::Track(clip.wav))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(state: JobState, engine: Engine) -> JobInfo<MusicDetails> {
        JobInfo {
            id: "music_1".into(),
            state,
            created: 5,
            progress: None,
            error: None,
            details: MusicDetails {
                engine,
                seed: 9,
                seconds: 30.0,
                format: Format::Ogg,
                loops: false,
                mode: None,
                meta: Meta {
                    bpm: Some(124),
                    ..Meta::default()
                },
                style: Some("house"),
                planner: Planner::default(),
                guidance: None,
                finish: Finish::default(),
                perform: None,
            },
        }
    }

    #[test]
    fn a_job_repeats_what_was_fixed() {
        let body = describe(&info(JobState::Queued, Engine::AceXl));
        assert_eq!(body["bpm"], 124);
        assert_eq!(body["style"], "house");
        assert_eq!(body["keyscale"], Value::Null);
    }

    #[test]
    fn a_job_says_whether_its_track_may_be_sold() {
        let ace = describe(&info(JobState::Queued, Engine::AceXl));
        assert_eq!(ace["license"], "MIT");
        assert_eq!(ace["commercial_use"], "yes");
        let musicgen = describe(&info(JobState::Completed, Engine::MusicGen));
        assert_eq!(musicgen["commercial_use"], "no");
    }

    #[test]
    fn only_a_completed_job_points_at_its_track() {
        let waiting = describe(&info(JobState::Running, Engine::Ace));
        assert!(waiting.get("content_url").is_none());
        let done = describe(&info(JobState::Completed, Engine::Ace));
        assert_eq!(done["content_url"], "/v1/audio/music/jobs/music_1/content");
    }
}
