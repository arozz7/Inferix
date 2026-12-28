//! Translation between Inferix's video jobs and `sd-server`'s native `vid_gen` API.
//!
//! `sd-server` puts a `generation_info` block in a finished job: the prompt and a script of
//! the settings, including the path of every model file. Nothing is copied from its answer
//! except the fields named here, so that block, and anything else it may add, stays behind.

use serde_json::{json, Value};

use super::failure::{classify, Cause};
use super::video::VideoJob;
use super::video_continue::Reference;

/// Where a job stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JobState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    /// The word clients see.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// A finished clip.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Clip {
    /// The WebM file, as base64.
    pub b64_json: String,
    pub fps: u64,
    pub frames: u64,
}

/// What a client may learn from `sd-server`'s answer about a job.
#[derive(Debug)]
pub(crate) struct JobReport {
    pub state: JobState,
    /// Stage and counts only, for a progress bar.
    pub progress: Option<Value>,
    pub clip: Option<Clip>,
    /// Why a failed job failed, when `sd-server`'s message names a cause. Its words are
    /// dropped: they can hold a path.
    pub failure: Option<Cause>,
}

/// The body for `POST /sdcpp/v1/vid_gen`. The settings are those of a distilled model:
/// Euler and a guidance of 1.
pub(crate) fn submit_body(job: &VideoJob) -> Value {
    let mut body = json!({
        "prompt": job.prompt,
        "width": job.width,
        "height": job.height,
        "seed": job.seed,
        "video_frames": job.frames,
        "fps": job.fps,
        "output_format": "webm",
        "sample_params": {
            "sample_method": "euler",
            "sample_steps": job.steps,
            "guidance": {"txt_cfg": 1.0},
        },
    });
    if let Some(sigmas) = &job.sigmas {
        body["sample_params"]["custom_sigmas"] = json!(sigmas);
    }
    if let Some(image) = &job.image {
        body["init_image"] = json!(image);
    }
    if let Some(image) = &job.end_image {
        body["end_image"] = json!(image);
    }
    if !job.ref_images.is_empty() {
        body["ref_images"] = json!(job.ref_images);
    }
    body
}

/// Add the end of an earlier clip to a body, as `sd-server`'s reference video.
pub(crate) fn add_reference(body: &mut Value, reference: &Reference) {
    body["ref_videos"] = json!([reference.frames]);
    if let Some(audio) = &reference.audio {
        body["ref_video_audios"] = json!([audio]);
    }
}

/// A job id that is safe to put in a URL: `sd-server`'s are letters, digits and dashes.
pub(crate) fn job_id(submitted: &Value) -> Option<&str> {
    submitted["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 64)
        .filter(|id| {
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Read a job from `sd-server`'s answer, keeping only what a client may see.
pub(crate) fn report(upstream: &Value) -> Result<JobReport, String> {
    let state = match upstream["status"].as_str() {
        Some("queued") => JobState::Queued,
        Some("generating") => JobState::Running,
        Some("completed") => JobState::Completed,
        Some("failed") => JobState::Failed,
        Some("cancelled") => JobState::Cancelled,
        _ => return Err("sd-server sent a job in an unknown state".into()),
    };
    let clip = if state == JobState::Completed {
        Some(clip(&upstream["result"])?)
    } else {
        None
    };
    Ok(JobReport {
        state,
        progress: progress(&upstream["progress"]),
        clip,
        failure: failure(&upstream["error"], state),
    })
}

fn failure(error: &Value, state: JobState) -> Option<Cause> {
    if state != JobState::Failed {
        return None;
    }
    let message = error["message"].as_str().or_else(|| error.as_str())?;
    classify(message)
}

fn clip(result: &Value) -> Result<Clip, String> {
    if result["output_format"].as_str() != Some("webm") {
        return Err("sd-server did not make a WebM clip".into());
    }
    let b64_json = result["b64_json"]
        .as_str()
        .filter(|data| !data.is_empty())
        .ok_or("sd-server sent no clip")?;
    Ok(Clip {
        b64_json: b64_json.to_string(),
        fps: result["fps"].as_u64().unwrap_or(0),
        frames: result["frame_count"].as_u64().unwrap_or(0),
    })
}

fn progress(upstream: &Value) -> Option<Value> {
    let stage = upstream["stage"].as_str()?;
    Some(json!({
        "stage": stage,
        "completed": upstream["completed"].as_u64(),
        "total": upstream["total"].as_u64(),
        "unit": upstream["unit"].as_str(),
    }))
}
