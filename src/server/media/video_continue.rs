//! Carrying on from an earlier clip: MiniMax H3's Ref2VA model is shown the end of it, as
//! a reference video with its sound, and makes what comes next.
//!
//! `sd-server` cannot read the WebM it writes, so `ffmpeg` takes the clip apart into
//! pictures and a WAV first. The clip may be an upload, so `ffmpeg` is told what kind of
//! file it is and may read nothing else.

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use axum::http::StatusCode;
use base64::Engine;

use super::child_run;
use super::images::{invalid, Rejected};
use super::video_jobs::VideoJobs;
use super::video_upscale::Container;
use super::video_upscale_process::Folder;
use super::video_wire::JobState;
use crate::config::VideoLimits;

/// Frames of the earlier clip shown to the model when a request does not say.
const DEFAULT_FRAMES: u32 = 56;
/// The longest earlier clip that is read, in frames at the model's rate.
const MAX_CLIP_FRAMES: u32 = 720;
/// Longest wait for one `ffmpeg` run.
const FFMPEG_LIMIT: Duration = Duration::from_secs(300);
/// The rate of the sound sent on.
const SAMPLE_RATE: &str = "32000";

/// Where the earlier clip comes from.
#[derive(Debug)]
pub(crate) enum Source {
    /// The clip itself.
    Upload(Bytes),
    /// The id of a finished video job, to be looked up by [`resolve`].
    Job(String),
}

/// A checked request to carry on from a clip.
#[derive(Debug)]
pub(crate) struct Continuation {
    pub source: Source,
    /// How many of the clip's last frames to show the model.
    pub frames: u32,
}

/// The end of the earlier clip, ready for `sd-server`: PNG pictures and a WAV, as base64.
#[derive(Debug)]
pub(crate) struct Reference {
    pub frames: Vec<String>,
    /// `None` for a clip without sound.
    pub audio: Option<String>,
}

/// Check the continuation fields of a request. `None` if it continues nothing.
pub(crate) fn check(
    job: Option<String>,
    video: Option<&str>,
    frames: Option<u32>,
    limits: &VideoLimits,
    has_ffmpeg: bool,
) -> Result<Option<Continuation>, Rejected> {
    if job.is_none() && video.is_none() {
        return match frames {
            Some(_) => Err(invalid(
                "`continue_frames` needs `continue_job` or `continue_video`",
            )),
            None => Ok(None),
        };
    }
    // The models that take reference pictures are the ones that take a reference clip.
    if limits.max_ref_images == 0 {
        return Err(invalid("this model cannot continue a clip"));
    }
    if !has_ffmpeg {
        return Err(invalid(
            "continuing a clip needs `ffmpeg_path` on the server",
        ));
    }
    let source = match (job, video) {
        (Some(_), Some(_)) => {
            return Err(invalid("send `continue_job` or `continue_video`, not both"))
        }
        (Some(id), None) if !id.is_empty() => Source::Job(id),
        (Some(_), None) => return Err(invalid("`continue_job` must not be empty")),
        (None, video) => Source::Upload(upload(video.unwrap_or_default())?),
    };
    let frames = match frames {
        Some(asked) if kept_frames(asked, asked, limits) == Some(asked) => asked,
        Some(_) => {
            return Err(invalid(format!(
                "`continue_frames` must be {}k+{} from {} to {}",
                limits.frame_step, limits.frame_offset, limits.min_frames, limits.max_frames
            )))
        }
        None => kept_frames(DEFAULT_FRAMES, DEFAULT_FRAMES, limits).unwrap_or(limits.min_frames),
    };
    Ok(Some(Continuation { source, frames }))
}

fn upload(video: &str) -> Result<Bytes, Rejected> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(video)
        .ok()
        .filter(|bytes| Container::of(bytes).is_some())
        .ok_or_else(|| invalid("`continue_video` must be a base64 WebM, Ogg or MP4 clip"))?;
    Ok(Bytes::from(bytes))
}

/// The most frames, up to `asked`, that a clip of `total` frames can give and that the
/// model's frame rule allows. `None` if that is fewer than the model's shortest clip.
pub(crate) fn kept_frames(total: u32, asked: u32, limits: &VideoLimits) -> Option<u32> {
    let most = total.min(asked).min(limits.max_frames);
    let steps = most.checked_sub(limits.frame_offset)? / limits.frame_step.max(1);
    let kept = steps * limits.frame_step + limits.frame_offset;
    (kept >= limits.min_frames).then_some(kept)
}

/// Put the clip itself in place of a job id.
pub(crate) fn resolve(source: &mut Source, jobs: &VideoJobs) -> Result<(), (StatusCode, String)> {
    let Source::Job(id) = source else {
        return Ok(());
    };
    let Some(info) = jobs.get(id) else {
        return Err((
            StatusCode::NOT_FOUND,
            "no such video job to continue; finished jobs are forgotten after a while".into(),
        ));
    };
    if info.state != JobState::Completed {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "the job to continue is {}, not completed",
                info.state.as_str()
            ),
        ));
    }
    let Some(clip) = jobs.result(id) else {
        return Err((
            StatusCode::GONE,
            "the clip to continue has been removed; send it as `continue_video`".into(),
        ));
    };
    *source = Source::Upload(clip);
    Ok(())
}

/// The arguments that read `input`, and nothing else, as the kind of file it is.
fn input_args(container: Container, input: &Path) -> Vec<String> {
    [
        "-v",
        "error",
        "-y",
        "-protocol_whitelist",
        "file",
        "-f",
        container.ffmpeg_name(),
        "-i",
    ]
    .map(String::from)
    .into_iter()
    .chain([input.display().to_string()])
    .collect()
}

/// The arguments that write the clip's frames as PNG pictures of the new clip's size.
pub(crate) fn frame_args(
    container: Container,
    input: &Path,
    pattern: &Path,
    (width, height): (u32, u32),
    fps: u32,
) -> Vec<String> {
    let filter = format!(
        "fps={fps},scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}"
    );
    let most = (MAX_CLIP_FRAMES + 1).to_string();
    let mut args = input_args(container, input);
    args.extend(["-map", "0:v:0", "-vf", &filter, "-frames:v", &most].map(String::from));
    args.push(pattern.display().to_string());
    args
}

/// The arguments that write `seconds` of the clip's sound, from `start`, as a WAV.
pub(crate) fn audio_args(
    container: Container,
    input: &Path,
    output: &Path,
    start: f64,
    seconds: f64,
) -> Vec<String> {
    let (start, seconds) = (format!("{start:.3}"), format!("{seconds:.3}"));
    let mut args = input_args(container, input);
    args.extend(
        [
            "-ss",
            &start,
            "-t",
            &seconds,
            "-map",
            "0:a:0",
            "-ac",
            "2",
            "-ar",
            SAMPLE_RATE,
            "-c:a",
            "pcm_s16le",
        ]
        .map(String::from),
    );
    args.push(output.display().to_string());
    args
}

/// Run `ffmpeg` in `folder`. An error carries the last thing it said.
async fn run(ffmpeg: &Path, folder: &Path, args: Vec<String>, cancel: &AtomicBool) -> Result<bool> {
    let log = folder.join("ffmpeg.log");
    let mut command = child_run::command(ffmpeg);
    command
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log)?)
        .kill_on_drop(true);
    child_run::finished(command, "video reader", &log, FFMPEG_LIMIT, cancel).await
}

/// Take the end of `clip` apart for `sd-server`, at the new clip's size and rate. `None` if
/// `cancel` was set.
pub(crate) async fn extract(
    ffmpeg: &Path,
    clip: &Bytes,
    asked: u32,
    limits: &VideoLimits,
    size: (u32, u32),
    cancel: &AtomicBool,
) -> Result<Option<Reference>> {
    let container = Container::of(clip).context("the clip to continue is not a video")?;
    let folder = Folder::new().await?;
    let path = folder.path();
    let input = path.join("earlier.bin");
    tokio::fs::write(&input, clip).await?;
    let pattern = path.join("%05d.png");
    let args = frame_args(container, &input, &pattern, size, limits.fps);
    if !run(ffmpeg, path, args, cancel).await? {
        return Ok(None);
    }
    let picture = |number: u32| path.join(format!("{number:05}.png"));
    let total = (1..=MAX_CLIP_FRAMES + 1)
        .take_while(|number| picture(*number).exists())
        .count() as u32;
    if total > MAX_CLIP_FRAMES {
        bail!("the clip to continue has more than {MAX_CLIP_FRAMES} frames");
    }
    let Some(kept) = kept_frames(total, asked, limits) else {
        bail!(
            "the clip to continue has {total} frames; at least {} are needed",
            limits.min_frames
        );
    };
    let mut frames = Vec::with_capacity(kept as usize);
    for number in total - kept + 1..=total {
        frames.push(encoded(&picture(number)).await?);
    }

    let wav = path.join("sound.wav");
    let fps = f64::from(limits.fps.max(1));
    let args = audio_args(
        container,
        &input,
        &wav,
        f64::from(total - kept) / fps,
        f64::from(kept) / fps,
    );
    // A clip without a sound track makes ffmpeg fail here; it is continued without sound.
    let audio = match run(ffmpeg, path, args, cancel).await {
        Ok(true) => Some(encoded(&wav).await?),
        Ok(false) => return Ok(None),
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "no sound read from the clip to continue");
            None
        }
    };
    Ok(Some(Reference { frames, audio }))
}

async fn encoded(file: &Path) -> Result<String> {
    Ok(base64::engine::general_purpose::STANDARD.encode(tokio::fs::read(file).await?))
}
