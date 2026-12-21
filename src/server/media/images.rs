//! Translation between Inferix's image API and `sd-server`'s.
//!
//! `sd-server` takes only a few OpenAI fields; the rest travel inside the prompt, in an
//! `<sd_cpp_extra_args>` block.

use axum::body::Bytes;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::cutout::Background;
use super::loras::{self, LoraRequest};
use super::masks::PasteBack;
use super::png_clean::clean_base64;
use crate::config::{MediaConfig, MediaModel};

const DEFAULT_SIDE: u32 = 1024;
pub(super) const SIDES: std::ops::RangeInclusive<u32> =
    crate::config::MIN_SIDE..=crate::config::MAX_SIDE;
const TAG: &str = "sd_cpp_extra_args";

#[derive(Debug, Deserialize)]
pub(super) struct ImageRequest {
    pub prompt: String,
    pub model: Option<String>,
    pub negative_prompt: Option<String>,
    pub size: Option<String>,
    pub n: Option<u32>,
    pub steps: Option<u32>,
    pub guidance_scale: Option<f32>,
    pub seed: Option<i64>,
    pub response_format: Option<String>,
    pub background: Option<String>,
    /// Make the picture repeat without seams. Generations only.
    #[serde(default)]
    pub tileable: bool,
    /// A style LoRA from the server's list.
    pub lora: Option<LoraRequest>,
}

/// A request that has been checked and translated.
#[derive(Debug)]
pub(crate) struct ImageJob {
    pub model: MediaModel,
    /// The body to send to `sd-server`.
    pub body: Value,
    /// Pictures to edit; empty for a generation.
    pub images: Vec<Bytes>,
    /// The edit starts from a picture, so `body` is for `sd-server`'s `img2img` route.
    pub from_picture: bool,
    /// Cut the background out of the finished pictures.
    pub transparent: bool,
    /// Repair the finished picture so that it repeats without seams.
    pub tileable: bool,
    /// For a masked edit: the picture to paste the results back into.
    pub paste: Option<PasteBack>,
    pub seed: i64,
    pub width: u32,
    pub height: u32,
    /// Fields of the request that this model cannot use.
    pub ignored: Vec<&'static str>,
}

/// Why a request was turned down.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Rejected {
    /// No image model is configured.
    NotConfigured,
    /// The request is wrong; the text says how.
    Invalid(String),
}

pub(super) fn invalid(message: impl Into<String>) -> Rejected {
    Rejected::Invalid(message.into())
}

/// Check a request and translate it. `random_seed` is used when the client sends none,
/// so that the seed of every image can be reported.
pub(crate) fn prepare(
    body: &[u8],
    media: &MediaConfig,
    random_seed: i64,
) -> Result<ImageJob, Rejected> {
    if !media.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let request: ImageRequest =
        serde_json::from_slice(body).map_err(|e| invalid(format!("invalid request: {e}")))?;
    build(request, media, random_seed)
}

/// The checks and translation common to generation and editing.
pub(super) fn build(
    request: ImageRequest,
    media: &MediaConfig,
    random_seed: i64,
) -> Result<ImageJob, Rejected> {
    if request.prompt.trim().is_empty() {
        return Err(invalid("`prompt` is required"));
    }
    // sd-server reads settings from this tag, so a client must not be able to add one.
    if request.prompt.contains(TAG) {
        return Err(invalid(format!("`prompt` must not contain `{TAG}`")));
    }
    if request
        .response_format
        .as_deref()
        .is_some_and(|format| format != "b64_json")
    {
        return Err(invalid("only `response_format: b64_json` is supported"));
    }
    let background = Background::parse(request.background.as_deref(), &media.background)?;
    let model = media.find(request.model.as_deref()).ok_or_else(|| {
        let names: Vec<&str> = media.image_models().map(|m| m.name.as_str()).collect();
        invalid(format!(
            "unknown image model; available: {}",
            names.join(", ")
        ))
    })?;
    let (width, height) = parse_size(request.size.as_deref())?;
    model
        .sizes
        .allows(width, height)
        .map_err(|why| invalid(format!("model `{}`: {why}", model.name)))?;
    let count = request.n.unwrap_or(1);
    if !(1..=8).contains(&count) {
        return Err(invalid("`n` must be from 1 to 8"));
    }
    if request
        .steps
        .is_some_and(|steps| !(1..=100).contains(&steps))
    {
        return Err(invalid("`steps` must be from 1 to 100"));
    }

    let lora = loras::resolve(request.lora.as_ref(), &media.lora, model)?;
    if request.tileable {
        check_tileable(background, count, width, height)?;
    }

    let seed = request.seed.filter(|s| *s >= 0).unwrap_or(random_seed);
    let mut ignored = Vec::new();
    let extra = extra_args(&request, model, seed, &mut ignored);
    // `<` is escaped so that no value can end the block early.
    let extra = extra.to_string().replace('<', "\\u003c");

    let mut body = json!({
        "prompt": format!("{}<{TAG}>{extra}</{TAG}>", request.prompt),
        "size": format!("{width}x{height}"),
        "n": count,
    });
    if let Some(lora) = lora {
        body["lora"] = lora;
    }

    Ok(ImageJob {
        model: model.clone(),
        body,
        images: Vec::new(),
        from_picture: false,
        transparent: background == Background::Transparent,
        tileable: request.tileable,
        paste: None,
        seed,
        width,
        height,
        ignored,
    })
}

fn check_tileable(
    background: Background,
    count: u32,
    width: u32,
    height: u32,
) -> Result<(), Rejected> {
    if background == Background::Transparent {
        return Err(invalid("a `tileable` picture cannot be transparent"));
    }
    if count != 1 {
        return Err(invalid("`n` must be 1 for a `tileable` picture"));
    }
    let suits = |side: u32| side >= 256 && side.is_multiple_of(16);
    if !suits(width) || !suits(height) {
        return Err(invalid(
            "`size` of a `tileable` picture must have sides from 256, in steps of 16",
        ));
    }
    Ok(())
}

/// The settings that have no OpenAI field.
fn extra_args(
    request: &ImageRequest,
    model: &MediaModel,
    seed: i64,
    ignored: &mut Vec<&'static str>,
) -> Value {
    let mut extra = Map::new();
    let mut sample = Map::new();
    extra.insert("seed".into(), json!(seed));
    if let Some(steps) = request.steps {
        sample.insert("sample_steps".into(), json!(steps));
    }
    if let Some(scale) = request.guidance_scale {
        if model.accepts_guidance {
            sample.insert("guidance".into(), json!({ "txt_cfg": scale }));
        } else {
            ignored.push("guidance_scale");
        }
    }
    if let Some(negative) = request.negative_prompt.as_deref().filter(|n| !n.is_empty()) {
        if model.accepts_guidance {
            extra.insert("negative_prompt".into(), json!(negative));
        } else {
            ignored.push("negative_prompt");
        }
    }
    if !sample.is_empty() {
        extra.insert("sample_params".into(), Value::Object(sample));
    }
    Value::Object(extra)
}

pub(super) fn parse_size(size: Option<&str>) -> Result<(u32, u32), Rejected> {
    let Some(size) = size else {
        return Ok((DEFAULT_SIDE, DEFAULT_SIDE));
    };
    size.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .filter(|(w, h)| SIDES.contains(w) && SIDES.contains(h))
        .ok_or_else(|| invalid("`size` must look like 1024x1024, with sides from 64 to 2048"))
}

/// An answer of `sd-server`'s `img2img` route, in the shape of its other routes.
pub(super) fn from_sdapi(answer: &Value, created: u64) -> Value {
    let data: Vec<Value> = answer["images"]
        .as_array()
        .map(|images| {
            images
                .iter()
                .map(|image| json!({ "b64_json": image }))
                .collect()
        })
        .unwrap_or_default();
    json!({ "created": created, "data": data })
}

/// The reply to the client, from `sd-server`'s.
pub(crate) fn reply(job: &ImageJob, upstream: &Value) -> Result<Value, String> {
    let images: Vec<&str> = upstream["data"]
        .as_array()
        .map(|data| {
            data.iter()
                .filter_map(|item| item["b64_json"].as_str())
                .collect()
        })
        .unwrap_or_default();
    if images.is_empty() {
        return Err("sd-server returned no image".to_string());
    }
    let data: Vec<Value> = images
        .iter()
        .zip(0..)
        .map(|(image, index)| {
            let (width, height) = picture_size(image).unwrap_or((job.width, job.height));
            json!({
                "b64_json": clean_base64(image),
                "seed": job.seed.saturating_add(index),
                "width": width,
                "height": height,
            })
        })
        .collect();
    let mut reply = json!({
        "created": upstream["created"],
        "model": job.model.name,
        "data": data,
    });
    if !job.ignored.is_empty() {
        reply["ignored"] = json!(job.ignored);
    }
    Ok(reply)
}

/// The size of a base64 picture, from its header. `sd-server` rounds the size asked for
/// up to one the model can make.
fn picture_size(encoded: &str) -> Option<(u32, u32)> {
    // 44 characters hold the 33 bytes of a PNG's signature and header.
    let start = encoded.get(..44)?;
    let header = base64::engine::general_purpose::STANDARD
        .decode(start)
        .ok()?;
    let size = imagesize::blob_size(&header).ok()?;
    Some((size.width.try_into().ok()?, size.height.try_into().ok()?))
}
