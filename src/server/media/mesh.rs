//! 3D models from a picture or a prompt: the request, checked before the job is accepted.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::str::FromStr;

use anyhow::Result;
use axum::body::Bytes;
use serde_json::json;

use super::cutout::{flatten, Cutter};
use super::edits::{check_pictures, upright};
use super::images::{self, invalid, ImageJob, Rejected};
use crate::config::{MediaConfig, MeshConfig};

const TRIPOSR_TRIANGLES: RangeInclusive<u32> = 500..=200_000;
const TRELLIS_TRIANGLES: RangeInclusive<u32> = 1_000..=300_000;
const RESOLUTIONS: RangeInclusive<u32> = 128..=512;
const THRESHOLDS: RangeInclusive<f32> = 1.0..=100.0;
const HEIGHTS: RangeInclusive<f32> = 0.01..=1000.0;
/// Models one request may have made in search of a good one.
const ATTEMPTS: RangeInclusive<u32> = 1..=3;
/// Texture sizes on offer; 0 asks for no texture image.
const TEXTURES: [u32; 4] = [0, 512, 1024, 2048];
/// Fields that only TripoSR has a use for.
const TRIPOSR_ONLY: [&str; 2] = ["resolution", "threshold"];
/// Added to a prompt, so that the picture is one a 3D model can be made from.
const PICTURE_STYLE: &str = "A single object, the whole object in view, centred, \
    three-quarter view, plain white background, soft even lighting.";

/// What makes the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Generator {
    Trellis,
    TripoSr,
}

impl Generator {
    /// The name a request selects it by.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Trellis => "trellis2",
            Self::TripoSr => "triposr",
        }
    }

    /// The generators that are set up, the default first.
    pub(crate) fn available(config: &MeshConfig) -> Vec<Self> {
        let mut all = Vec::new();
        if config.trellis.is_configured() {
            all.push(Self::Trellis);
        }
        if config.triposr_ready() {
            all.push(Self::TripoSr);
        }
        all
    }
}

/// How a model is to be made. The defaults suit a game prop.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MeshOptions {
    pub triangles: u32,
    /// TripoSR: grid the surface is found on.
    pub resolution: u32,
    /// TripoSR: density at which the surface is drawn.
    pub threshold: f32,
    /// Side of the baked texture in pixels, or 0.
    pub texture: u32,
    /// Height of the model in metres.
    pub height: f32,
}

impl Default for MeshOptions {
    fn default() -> Self {
        Self {
            triangles: 15_000,
            resolution: 256,
            threshold: 25.0,
            texture: 1024,
            height: 1.0,
        }
    }
}

/// What the model is made from.
#[derive(Debug)]
pub(crate) enum Source {
    Picture {
        picture: Bytes,
        /// The picture has transparency already, so there is nothing to cut out.
        cut_out: bool,
    },
    /// An image job that draws the object first and cuts it out.
    Prompt(Box<ImageJob>),
}

/// A checked request.
#[derive(Debug)]
pub(crate) struct MeshJob {
    pub generator: Generator,
    pub source: Source,
    pub seed: i64,
    /// Models to make at most; more than one only where models are checked.
    pub attempts: u32,
    pub options: MeshOptions,
}

/// Check the parts of a `/v1/3d/generations` form. `random_seed` is used when the form
/// names no seed.
pub(crate) fn prepare(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
    random_seed: i64,
) -> Result<MeshJob, Rejected> {
    let available = Generator::available(&media.mesh);
    if available.is_empty() || !media.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut pictures = Vec::new();
    let mut fields = HashMap::new();
    for (name, content) in parts {
        if name == "image" {
            pictures.push(content);
        } else {
            fields.insert(name, String::from_utf8_lossy(&content).trim().to_string());
        }
    }
    let generator = generator(fields.remove("model"), &available)?;
    let prompt = fields.remove("prompt").filter(|p| !p.is_empty());
    let pinned: Option<i64> = number(&mut fields, "seed")?;
    let seed = pinned.unwrap_or(random_seed);
    let attempts = attempts(&mut fields, generator, pinned.is_some(), media)?;
    if !(0..=i64::from(i32::MAX)).contains(&seed) {
        return Err(invalid(format!("`seed` must be from 0 to {}", i32::MAX)));
    }
    let options = options(fields, generator)?;
    let source = match (prompt, pictures.len()) {
        (Some(prompt), 0) => drawn(&prompt, seed, media)?,
        (None, 1) => given(pictures, media)?,
        (None, 0) => return Err(invalid("send an `image` or a `prompt`")),
        (None, _) => return Err(invalid("send one `image` at a time")),
        (Some(_), _) => return Err(invalid("send an `image` or a `prompt`, not both")),
    };
    Ok(MeshJob {
        generator,
        source,
        seed,
        attempts,
        options,
    })
}

fn attempts(
    fields: &mut HashMap<String, String>,
    generator: Generator,
    seed_pinned: bool,
    media: &MediaConfig,
) -> Result<u32, Rejected> {
    let can_retry = generator == Generator::Trellis && media.similarity.is_configured();
    if !fields.contains_key("attempts") {
        // A pinned seed asks for that model, not for whichever comes out best.
        let default = media
            .mesh
            .check
            .attempts
            .clamp(*ATTEMPTS.start(), *ATTEMPTS.end());
        return Ok(if can_retry && !seed_pinned {
            default
        } else {
            1
        });
    }
    let asked = within(fields, "attempts", 1, ATTEMPTS)?;
    if asked > 1 && generator != Generator::Trellis {
        return Err(invalid(
            "more than one of `attempts` is for the `trellis2` model",
        ));
    }
    if asked > 1 && !can_retry {
        return Err(invalid(
            "more than one of `attempts` needs picture similarity, which is not set up on \
             this server",
        ));
    }
    Ok(asked)
}

fn generator(asked: Option<String>, available: &[Generator]) -> Result<Generator, Rejected> {
    let Some(asked) = asked else {
        return available.first().copied().ok_or(Rejected::NotConfigured);
    };
    available
        .iter()
        .find(|generator| generator.name() == asked)
        .copied()
        .ok_or_else(|| {
            let names: Vec<&str> = available.iter().map(|g| g.name()).collect();
            invalid(format!("`model` must be one of: {}", names.join(", ")))
        })
}

fn drawn(prompt: &str, seed: i64, media: &MediaConfig) -> Result<Source, Rejected> {
    if !media.background.is_configured() {
        return Err(invalid(
            "`prompt` needs background removal, which is not set up on this server",
        ));
    }
    let request = json!({
        "prompt": format!("{prompt}. {PICTURE_STYLE}"),
        "size": "1024x1024",
        "background": "transparent",
        "seed": seed,
    });
    let job = images::prepare(request.to_string().as_bytes(), media, seed)?;
    Ok(Source::Prompt(Box::new(job)))
}

fn given(mut pictures: Vec<Bytes>, media: &MediaConfig) -> Result<Source, Rejected> {
    check_pictures(&pictures)?;
    let picture = pictures
        .pop()
        .ok_or_else(|| invalid("`image` is required"))?;
    let picture = upright(picture, 0)?;
    let cut_out = flatten(picture.clone())?.was_transparent;
    if !cut_out && !media.background.is_configured() {
        return Err(invalid(
            "`image` must be transparent around the object: background removal is not set up \
             on this server",
        ));
    }
    Ok(Source::Picture { picture, cut_out })
}

fn options(
    mut fields: HashMap<String, String>,
    generator: Generator,
) -> Result<MeshOptions, Rejected> {
    let triangles = match generator {
        Generator::Trellis => TRELLIS_TRIANGLES,
        Generator::TripoSr => TRIPOSR_TRIANGLES,
    };
    if generator != Generator::TripoSr {
        if let Some(name) = TRIPOSR_ONLY.iter().find(|name| fields.contains_key(**name)) {
            return Err(invalid(format!(
                "`{name}` is a setting of the `triposr` model"
            )));
        }
    }
    let default = MeshOptions::default();
    let options = MeshOptions {
        triangles: within(&mut fields, "triangles", default.triangles, triangles)?,
        resolution: within(&mut fields, "resolution", default.resolution, RESOLUTIONS)?,
        threshold: within(&mut fields, "threshold", default.threshold, THRESHOLDS)?,
        texture: number(&mut fields, "texture")?.unwrap_or(default.texture),
        height: within(&mut fields, "height", default.height, HEIGHTS)?,
    };
    if !TEXTURES.contains(&options.texture) {
        return Err(invalid("`texture` must be 0, 512, 1024 or 2048"));
    }
    // Without a texture, trellis-cli skips its cleanup and writes millions of triangles.
    if generator == Generator::Trellis && options.texture == 0 {
        return Err(invalid("`texture` can only be 0 with the `triposr` model"));
    }
    if let Some(name) = fields.keys().next() {
        return Err(invalid(format!(
            "unknown field `{name}`; send `image` or `prompt`, and optionally `model`, `seed`, \
             `attempts`, `triangles`, `texture` or `height`"
        )));
    }
    Ok(options)
}

fn number<T: FromStr>(
    fields: &mut HashMap<String, String>,
    name: &str,
) -> Result<Option<T>, Rejected> {
    fields
        .remove(name)
        .map(|value| {
            value
                .parse()
                .map_err(|_| invalid(format!("`{name}` must be a number")))
        })
        .transpose()
}

fn within<T>(
    fields: &mut HashMap<String, String>,
    name: &str,
    default: T,
    range: RangeInclusive<T>,
) -> Result<T, Rejected>
where
    T: FromStr + PartialOrd + std::fmt::Display,
{
    let value = number(fields, name)?.unwrap_or(default);
    if !range.contains(&value) {
        return Err(invalid(format!(
            "`{name}` must be from {} to {}",
            range.start(),
            range.end()
        )));
    }
    Ok(value)
}

/// The picture the model is given: the object with transparency around it. Cutting it out
/// runs on the CPU, so it is done before the GPU is taken.
pub(crate) async fn object<C: Cutter>(
    cutter: Option<&C>,
    picture: Bytes,
    cut_out: bool,
) -> Result<Bytes> {
    match cutter {
        Some(cutter) if !cut_out => cutter.cut(picture).await,
        _ => Ok(picture),
    }
}
