//! Checks on a video request, before any GPU time is spent on it.
//!
//! Sides are multiples of 32. Which frame counts are valid depends on the model (8k+1 for
//! LTX-2.5, 17k+5 for MiniMax H3), so that comes from its settings.
//! The GPU runs out of memory on clips larger than the model's limits, so those are
//! refused here, in words the client can act on.

use base64::Engine;
use serde::Deserialize;

use super::images::{invalid, Rejected};
use super::video_continue::{self, Continuation};
use crate::config::{MediaConfig, MediaModel, VideoLimits};

/// The file format of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VideoFormat {
    /// What `sd-server` writes: VP8 in WebM.
    Webm,
    /// Ogg Theora, which Godot 4 plays. Made from the WebM by `ffmpeg`.
    Ogv,
}

impl VideoFormat {
    /// The word clients send and see.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Webm => "webm",
            Self::Ogv => "ogv",
        }
    }

    /// The `Content-Type` of a clip in this format.
    pub(crate) fn mime(self) -> &'static str {
        match self {
            Self::Webm => "video/webm",
            Self::Ogv => "video/ogg",
        }
    }
}

/// Sides are multiples of this.
const SIDE_STEP: u32 = 32;
/// The longest prompt, in bytes.
const MAX_PROMPT_BYTES: usize = 8 * 1024;

#[derive(Debug, Deserialize)]
pub(super) struct VideoRequest {
    pub prompt: String,
    pub model: Option<String>,
    /// A starting picture, as base64. Without one the clip comes from the prompt alone.
    pub image: Option<String>,
    /// A picture the clip should end on, as base64. It needs a starting picture too.
    pub end_image: Option<String>,
    /// Pictures of who or what should appear, as base64. The prompt names them
    /// `<Picture 1>`, `<Picture 2>` and so on.
    pub ref_images: Option<Vec<String>>,
    /// A finished video job whose clip this one carries on from.
    pub continue_job: Option<String>,
    /// The clip to carry on from, as base64, instead of a job id.
    pub continue_video: Option<String>,
    /// How many of that clip's last frames the model is shown.
    pub continue_frames: Option<u32>,
    pub size: Option<String>,
    pub frames: Option<u32>,
    pub seed: Option<i64>,
    /// Denoising steps. Without it the model's own number is used.
    pub steps: Option<u32>,
    /// `webm` (the default) or `ogv`.
    pub output_format: Option<String>,
}

/// A request that has been checked.
#[derive(Debug)]
pub(crate) struct VideoJob {
    pub model: MediaModel,
    pub prompt: String,
    /// The starting picture, as base64; it decodes, but is not otherwise looked at.
    pub image: Option<String>,
    /// The picture the clip ends on, as base64; checked like `image`.
    pub end_image: Option<String>,
    /// Reference pictures in the prompt's order, checked like `image`. Often empty.
    pub ref_images: Vec<String>,
    /// The clip to carry on from, if any.
    pub continuation: Option<Continuation>,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: u32,
    pub steps: u32,
    /// The noise schedule for those steps, for a model that needs a particular one.
    pub sigmas: Option<Vec<f64>>,
    pub seed: i64,
    pub format: VideoFormat,
}

/// Check a request. `random_seed` is used when the client sends none, so that the seed of
/// every clip can be reported.
pub(crate) fn prepare(
    body: &[u8],
    media: &MediaConfig,
    random_seed: i64,
) -> Result<VideoJob, Rejected> {
    if media.sd_server_path.is_none() || media.video_models().next().is_none() {
        return Err(Rejected::NotConfigured);
    }
    let request: VideoRequest = serde_json::from_slice(body)
        .map_err(|error| invalid(format!("invalid request body: {error}")))?;
    if request.prompt.trim().is_empty() {
        return Err(invalid("`prompt` must not be empty"));
    }
    if request.prompt.len() > MAX_PROMPT_BYTES {
        return Err(invalid(format!(
            "`prompt` must be at most {MAX_PROMPT_BYTES} bytes"
        )));
    }
    let model = media.find_video(request.model.as_deref()).ok_or_else(|| {
        let names: Vec<&str> = media.video_models().map(|m| m.name.as_str()).collect();
        invalid(format!(
            "unknown video model; available: {}",
            names.join(", ")
        ))
    })?;
    let limits = &model.video;
    let (width, height) = parse_size(request.size.as_deref(), model)?;
    let frames = request.frames.unwrap_or(limits.default_frames);
    check_frames(frames, limits)?;
    if let Some(image) = request.image.as_deref() {
        if !limits.image_input {
            return Err(invalid("this model does not take a starting `image`"));
        }
        check_image("image", image)?;
    }
    if let Some(end) = request.end_image.as_deref() {
        if !limits.end_image_input {
            return Err(invalid("this model does not take an `end_image`"));
        }
        if request.image.is_none() {
            return Err(invalid("`end_image` needs a starting `image` too"));
        }
        check_image("end_image", end)?;
    }
    let ref_images = request.ref_images.unwrap_or_default();
    let has_guide = request.image.is_some() || request.end_image.is_some();
    check_references(&ref_images, has_guide, limits)?;
    let continuation = video_continue::check(
        request.continue_job,
        request.continue_video.as_deref(),
        request.continue_frames,
        limits,
        media.ffmpeg_path.is_some(),
    )?;
    if continuation.is_some() && has_guide {
        return Err(invalid(
            "a continued clip cannot take `image` or `end_image`",
        ));
    }
    let steps = request.steps.unwrap_or(limits.steps);
    check_steps(steps, limits)?;
    let format = parse_format(request.output_format.as_deref(), media)?;
    Ok(VideoJob {
        model: model.clone(),
        prompt: request.prompt,
        image: request.image,
        end_image: request.end_image,
        ref_images,
        continuation,
        width,
        height,
        frames,
        fps: limits.fps,
        steps,
        sigmas: limits.schedule(steps).map(<[f64]>::to_vec),
        seed: request.seed.filter(|s| *s >= 0).unwrap_or(random_seed),
        format,
    })
}

fn parse_format(format: Option<&str>, media: &MediaConfig) -> Result<VideoFormat, Rejected> {
    match format {
        None | Some("webm") => Ok(VideoFormat::Webm),
        Some("ogv") if media.ffmpeg_path.is_some() => Ok(VideoFormat::Ogv),
        Some("ogv") => Err(invalid(
            "`output_format` ogv is not available: this server has no `ffmpeg` set up",
        )),
        Some(_) => Err(invalid("`output_format` must be webm or ogv")),
    }
}

fn parse_size(size: Option<&str>, model: &MediaModel) -> Result<(u32, u32), Rejected> {
    let limits = &model.video;
    let Some(size) = size else {
        return Ok((limits.default_width, limits.default_height));
    };
    let (width, height): (u32, u32) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .filter(|(w, h)| *w > 0 && *h > 0 && w % SIDE_STEP == 0 && h % SIDE_STEP == 0)
        .ok_or_else(|| {
            invalid(format!(
                "`size` must look like 960x544, with sides that are multiples of {SIDE_STEP}"
            ))
        })?;
    if u64::from(width) * u64::from(height) > u64::from(limits.max_pixels) {
        return Err(invalid(format!(
            "`size` is too large: a frame may have at most {} pixels",
            limits.max_pixels
        )));
    }
    Ok((width, height))
}

fn check_frames(frames: u32, limits: &VideoLimits) -> Result<(), Rejected> {
    if !limits.allows_frames(frames) {
        return Err(invalid(format!(
            "`frames` must be {}, at least {}",
            limits.frame_rule(),
            limits.min_frames
        )));
    }
    if frames > limits.max_frames {
        return Err(invalid(format!(
            "`frames` must be at most {}",
            limits.max_frames
        )));
    }
    Ok(())
}

fn check_steps(steps: u32, limits: &VideoLimits) -> Result<(), Rejected> {
    let choices = limits.step_choices();
    let Some((last, rest)) = choices.split_last() else {
        if (1..=limits.max_steps).contains(&steps) {
            return Ok(());
        }
        return Err(invalid(format!(
            "`steps` must be from 1 to {}",
            limits.max_steps
        )));
    };
    if choices.contains(&steps) {
        return Ok(());
    }
    let rest: Vec<String> = rest.iter().map(ToString::to_string).collect();
    let listed = if rest.is_empty() {
        last.to_string()
    } else {
        format!("{} or {last}", rest.join(", "))
    };
    Err(invalid(format!("`steps` must be {listed} for this model")))
}

/// Reference pictures: only as many as the model takes, and never with a starting or end
/// picture, which `sd-server` cannot combine them with.
fn check_references(
    pictures: &[String],
    has_guide: bool,
    limits: &VideoLimits,
) -> Result<(), Rejected> {
    if pictures.is_empty() {
        return Ok(());
    }
    let most = limits.max_ref_images;
    if most == 0 {
        return Err(invalid("this model does not take `ref_images`"));
    }
    if pictures.len() > most as usize {
        return Err(invalid(format!(
            "`ref_images` takes at most {most} pictures"
        )));
    }
    if has_guide {
        return Err(invalid(
            "`ref_images` cannot be combined with `image` or `end_image`",
        ));
    }
    pictures
        .iter()
        .enumerate()
        .try_for_each(|(index, picture)| check_image(&format!("ref_images[{index}]"), picture))
}

fn check_image(field: &str, image: &str) -> Result<(), Rejected> {
    match base64::engine::general_purpose::STANDARD.decode(image) {
        Ok(bytes) if !bytes.is_empty() => Ok(()),
        _ => Err(invalid(format!("`{field}` must be a base64 picture"))),
    }
}
