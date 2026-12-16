//! Larger pictures: the request, and what is done round the upscaling model.
//!
//! The model reads and writes opaque pictures at four times the size. Transparency is taken
//! off first, scaled on its own and put back.

use std::collections::HashMap;
use std::io::Cursor;

use anyhow::{Context, Result};
use axum::body::Bytes;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage, Rgba, RgbaImage};

use super::edits::{check_pictures, upright};
use super::images::{invalid, Rejected};
use crate::config::MediaConfig;

/// Largest picture accepted. At four times the size it is 16 times as many pixels.
const MAX_PIXELS: usize = 1536 * 1536;
/// How far colour is spread into transparent pixels, so that edges do not pick up whatever
/// was hidden under them.
const BLEED: usize = 8;

/// Where the model runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Device {
    /// Slower, and leaves the loaded models where they are.
    Cpu,
    /// Takes the GPU, like an image job.
    Gpu,
}

/// A checked request.
#[derive(Debug)]
pub(crate) struct UpscaleJob {
    pub picture: Bytes,
    /// How many times as wide and as tall the answer is: 2 or 4.
    pub scale: u32,
    pub device: Device,
}

/// Check the parts of a `/v1/images/upscale` form.
pub(crate) fn prepare(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
) -> Result<UpscaleJob, Rejected> {
    if !media.upscale.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut images = Vec::new();
    let mut fields = HashMap::new();
    for (name, content) in parts {
        match name.as_str() {
            "image" => images.push(content),
            "scale" | "device" => {
                fields.insert(name, String::from_utf8_lossy(&content).trim().to_string());
            }
            _ => {
                return Err(invalid(format!(
                    "unknown field `{name}`; send `image`, `scale` or `device`"
                )))
            }
        }
    }
    let scale = match fields.get("scale").map(String::as_str) {
        None | Some("4") => 4,
        Some("2") => 2,
        Some(_) => return Err(invalid("`scale` must be 2 or 4")),
    };
    let device = match fields.get("device").map(String::as_str) {
        None | Some("cpu") => Device::Cpu,
        Some("gpu") if media.is_configured() => Device::Gpu,
        Some("gpu") => return Err(invalid("`device` gpu needs an image model to be set up")),
        Some(_) => return Err(invalid("`device` must be cpu or gpu")),
    };
    if images.len() > 1 {
        return Err(invalid("send one `image` at a time"));
    }
    check_pictures(&images)?;
    let picture = images.pop().ok_or_else(|| invalid("`image` is required"))?;
    let size = imagesize::blob_size(&picture).map_err(|_| invalid("`image` could not be read"))?;
    if size.width.saturating_mul(size.height) > MAX_PIXELS {
        return Err(invalid(
            "`image` is too large to upscale: at most about 1536x1536",
        ));
    }
    Ok(UpscaleJob {
        picture: upright(picture, 0)?,
        scale,
        device,
    })
}

/// Makes an opaque PNG four times as wide and as tall, so that tests can stand in for the model.
pub(crate) trait Upscaler {
    async fn times_four(&self, png: Bytes) -> Result<Bytes>;
}

/// `picture` at `scale` times its size, as a PNG, with its transparency if it had any.
pub(crate) async fn enlarge<U: Upscaler>(
    upscaler: &U,
    picture: Bytes,
    scale: u32,
) -> Result<Bytes> {
    let (opaque, alpha) = tokio::task::spawn_blocking(move || split(&picture)).await??;
    let answer = upscaler.times_four(opaque).await?;
    tokio::task::spawn_blocking(move || join(&answer, alpha, scale)).await?
}

/// The picture without transparency, as a PNG, and the transparency it had.
fn split(data: &[u8]) -> Result<(Bytes, Option<GrayImage>)> {
    let picture = image::load_from_memory(data)
        .context("the picture could not be read")?
        .into_rgba8();
    let transparent = picture.pixels().any(|p| p.0[3] != u8::MAX);
    let alpha = transparent.then(|| {
        GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
            Luma([picture.get_pixel(x, y).0[3]])
        })
    });
    Ok((png(bled(&picture).into())?, alpha))
}

/// The colours of `picture`, with those of the visible pixels spread into the invisible ones.
fn bled(picture: &RgbaImage) -> RgbImage {
    let (width, height) = picture.dimensions();
    let mut colours = RgbImage::from_fn(width, height, |x, y| {
        let [r, g, b, _] = picture.get_pixel(x, y).0;
        Rgb([r, g, b])
    });
    let mut known: Vec<bool> = picture.pixels().map(|p| p.0[3] > 0).collect();
    let at = |x: u32, y: u32| (y * width + x) as usize;
    for _ in 0..BLEED {
        if known.iter().all(|k| *k) {
            break;
        }
        let before = known.clone();
        for y in 0..height {
            for x in 0..width {
                if before[at(x, y)] {
                    continue;
                }
                let around = [
                    (x.checked_sub(1), Some(y)),
                    (Some(x + 1).filter(|x| *x < width), Some(y)),
                    (Some(x), y.checked_sub(1)),
                    (Some(x), Some(y + 1).filter(|y| *y < height)),
                ];
                let found = around.into_iter().find_map(|(nx, ny)| {
                    let (nx, ny) = (nx?, ny?);
                    before[at(nx, ny)].then(|| *colours.get_pixel(nx, ny))
                });
                if let Some(colour) = found {
                    colours.put_pixel(x, y, colour);
                    known[at(x, y)] = true;
                }
            }
        }
    }
    colours
}

/// The model's answer at the size asked for, with the transparency put back.
fn join(answer: &[u8], alpha: Option<GrayImage>, scale: u32) -> Result<Bytes> {
    let mut picture = image::load_from_memory(answer)
        .context("the upscaled picture could not be read")?
        .into_rgb8();
    let (width, height) = (picture.width() * scale / 4, picture.height() * scale / 4);
    if scale != 4 {
        picture = imageops::resize(&picture, width, height, FilterType::Lanczos3);
    }
    let Some(alpha) = alpha else {
        return png(picture.into());
    };
    let alpha = imageops::resize(&alpha, width, height, FilterType::CatmullRom);
    let joined = RgbaImage::from_fn(width, height, |x, y| {
        let [r, g, b] = picture.get_pixel(x, y).0;
        Rgba([r, g, b, alpha.get_pixel(x, y).0[0]])
    });
    png(joined.into())
}

fn png(picture: DynamicImage) -> Result<Bytes> {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner().into())
}
