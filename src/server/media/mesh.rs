//! 3D models from a picture: the request, checked before the GPU changes hands.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::str::FromStr;

use anyhow::Result;
use axum::body::Bytes;

use super::cutout::{flatten, Cutter};
use super::edits::{check_pictures, upright};
use super::images::{invalid, Rejected};
use crate::config::MediaConfig;

const TRIANGLES: RangeInclusive<u32> = 500..=200_000;
const RESOLUTIONS: RangeInclusive<u32> = 128..=512;
const THRESHOLDS: RangeInclusive<f32> = 1.0..=100.0;
const HEIGHTS: RangeInclusive<f32> = 0.01..=1000.0;
/// Texture sizes on offer; 0 colours the vertices instead.
const TEXTURES: [u32; 4] = [0, 512, 1024, 2048];

/// How a model is to be made. The defaults suit a game prop.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MeshOptions {
    pub triangles: u32,
    /// Grid the surface is found on.
    pub resolution: u32,
    /// Density at which the surface is drawn.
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

/// A checked request.
#[derive(Debug)]
pub(crate) struct MeshJob {
    pub picture: Bytes,
    /// The picture has transparency already, so there is nothing to cut out.
    pub cut_out: bool,
    pub options: MeshOptions,
}

/// Check the parts of a `/v1/3d/generations` form.
pub(crate) fn prepare(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
) -> Result<MeshJob, Rejected> {
    if !media.mesh.is_configured() || !media.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut images = Vec::new();
    let mut fields = HashMap::new();
    for (name, content) in parts {
        if name == "image" {
            images.push(content);
        } else {
            fields.insert(name, String::from_utf8_lossy(&content).trim().to_string());
        }
    }
    let options = options(fields)?;
    if images.len() > 1 {
        return Err(invalid("send one `image` at a time"));
    }
    check_pictures(&images)?;
    let picture = images.pop().ok_or_else(|| invalid("`image` is required"))?;
    let picture = upright(picture, 0)?;
    let cut_out = flatten(picture.clone())?.was_transparent;
    if !cut_out && !media.background.is_configured() {
        return Err(invalid(
            "`image` must be transparent around the object: background removal is not set up \
             on this server",
        ));
    }
    Ok(MeshJob {
        picture,
        cut_out,
        options,
    })
}

fn options(mut fields: HashMap<String, String>) -> Result<MeshOptions, Rejected> {
    let default = MeshOptions::default();
    let options = MeshOptions {
        triangles: within(&mut fields, "triangles", default.triangles, TRIANGLES)?,
        resolution: within(&mut fields, "resolution", default.resolution, RESOLUTIONS)?,
        threshold: within(&mut fields, "threshold", default.threshold, THRESHOLDS)?,
        texture: number(&mut fields, "texture")?.unwrap_or(default.texture),
        height: within(&mut fields, "height", default.height, HEIGHTS)?,
    };
    if !TEXTURES.contains(&options.texture) {
        return Err(invalid("`texture` must be 0, 512, 1024 or 2048"));
    }
    if let Some(name) = fields.keys().next() {
        return Err(invalid(format!(
            "unknown field `{name}`; send `image`, `triangles`, `resolution`, `threshold`, \
             `texture` or `height`"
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
