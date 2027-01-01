//! Larger pictures: the request, and what is done round the upscaling model.
//!
//! The models read and write opaque pictures. Transparency is taken off first, scaled on
//! its own and put back. Real-ESRGAN and WinkyUpscaler always answer at four times the
//! size; Kandinsky ImageSR answers at the size asked for.

use std::collections::HashMap;
use std::future::Future;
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
/// Largest picture Kandinsky accepts, as it works in tiles of one megapixel in the answer.
const KANDINSKY_MAX_PIXELS: usize = 1024 * 1024;
/// How inventive Kandinsky is, from 0 (faithful) to 8. 4 is the model's own default.
const MAX_CREATIVITY: u8 = 8;
const DEFAULT_CREATIVITY: u8 = 4;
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

/// Which model enlarges the picture. The ids are the ones in the model list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Model {
    /// Real-ESRGAN: fast, and kind to drawings.
    Esrgan,
    /// Kandinsky ImageSR 2.0: adds real detail to photographs. Needs the GPU.
    Kandinsky,
    /// ImageSR 2.0 Flash: the same program with weights half the size, for less GPU memory.
    KandinskyFlash,
    /// WinkyUpscaler 2: small enough for the processor.
    Winky(WinkyVariant),
}

/// Which of the two WinkyUpscaler 2 models.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WinkyVariant {
    /// A few seconds a picture.
    Fast,
    /// Larger, and slower.
    Detailed,
}

impl WinkyVariant {
    /// What the model is called by its own program.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Detailed => "detailed",
        }
    }
}

impl Model {
    /// The id of Real-ESRGAN in the model list.
    pub(crate) const ESRGAN_ID: &'static str = "upscaler";
    /// The id of Kandinsky in the model list.
    pub(crate) const KANDINSKY_ID: &'static str = "kandinsky-imagesr";
    /// The id of Kandinsky Flash in the model list.
    pub(crate) const KANDINSKY_FLASH_ID: &'static str = "kandinsky-imagesr-flash";
    /// The id of the fast WinkyUpscaler in the model list.
    pub(crate) const WINKY_FAST_ID: &'static str = "winky-fast";
    /// The id of the detailed WinkyUpscaler in the model list.
    pub(crate) const WINKY_DETAILED_ID: &'static str = "winky-detailed";

    /// Every model. When a request names none, the first that is set up is used.
    const ALL: [Self; 5] = [
        Self::Esrgan,
        Self::Kandinsky,
        Self::Winky(WinkyVariant::Fast),
        Self::Winky(WinkyVariant::Detailed),
        Self::KandinskyFlash,
    ];

    fn id(self) -> &'static str {
        match self {
            Model::Esrgan => Self::ESRGAN_ID,
            Model::Kandinsky => Self::KANDINSKY_ID,
            Model::KandinskyFlash => Self::KANDINSKY_FLASH_ID,
            Model::Winky(WinkyVariant::Fast) => Self::WINKY_FAST_ID,
            Model::Winky(WinkyVariant::Detailed) => Self::WINKY_DETAILED_ID,
        }
    }
}

/// A checked request.
#[derive(Debug)]
pub(crate) struct UpscaleJob {
    pub picture: Bytes,
    /// How many times as wide and as tall the answer is: 2 or 4.
    pub scale: u32,
    pub device: Device,
    pub model: Model,
    /// Only Kandinsky uses it: 0 to 8.
    pub creativity: u8,
}

/// Check the parts of a `/v1/images/upscale` form.
pub(crate) fn prepare(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
) -> Result<UpscaleJob, Rejected> {
    let mut images = Vec::new();
    let mut fields = HashMap::new();
    for (name, content) in parts {
        match name.as_str() {
            "image" => images.push(content),
            "scale" | "device" | "model" | "creativity" => {
                fields.insert(name, String::from_utf8_lossy(&content).trim().to_string());
            }
            _ => {
                return Err(invalid(format!(
                "unknown field `{name}`; send `image`, `scale`, `device`, `model` or `creativity`"
            )))
            }
        }
    }
    let scale = match fields.get("scale").map(String::as_str) {
        None | Some("4") => 4,
        Some("2") => 2,
        Some(_) => return Err(invalid("`scale` must be 2 or 4")),
    };
    let model = chosen_model(fields.get("model").map(String::as_str), media)?;
    let device = chosen_device(fields.get("device").map(String::as_str), model, media)?;
    let creativity = chosen_creativity(fields.get("creativity").map(String::as_str), model)?;
    if images.len() > 1 {
        return Err(invalid("send one `image` at a time"));
    }
    check_pictures(&images)?;
    let picture = images.pop().ok_or_else(|| invalid("`image` is required"))?;
    let size = imagesize::blob_size(&picture).map_err(|_| invalid("`image` could not be read"))?;
    let (limit, about) = match model {
        Model::Esrgan | Model::Winky(_) => (MAX_PIXELS, "1536x1536"),
        Model::Kandinsky | Model::KandinskyFlash => (KANDINSKY_MAX_PIXELS, "1024x1024"),
    };
    if size.width.saturating_mul(size.height) > limit {
        return Err(invalid(format!(
            "`image` is too large to upscale: at most about {about}"
        )));
    }
    Ok(UpscaleJob {
        picture: upright(picture, 0)?,
        scale,
        device,
        model,
        creativity,
    })
}

/// The model asked for, or else the first one that is set up.
fn chosen_model(asked: Option<&str>, media: &MediaConfig) -> Result<Model, Rejected> {
    let ready: Vec<Model> = Model::ALL
        .into_iter()
        .filter(|model| match model {
            Model::Esrgan => media.upscale.is_configured(),
            Model::Kandinsky => media.upscale.kandinsky.is_configured() && media.is_configured(),
            Model::KandinskyFlash => {
                media.upscale.kandinsky.flash_is_configured() && media.is_configured()
            }
            Model::Winky(_) => media.upscale.winky.is_configured(),
        })
        .collect();
    let Some(asked) = asked else {
        return ready.first().copied().ok_or(Rejected::NotConfigured);
    };
    let Some(model) = Model::ALL.into_iter().find(|model| model.id() == asked) else {
        let all: Vec<&str> = Model::ALL.iter().map(|model| model.id()).collect();
        return Err(invalid(format!("`model` must be {}", all.join(" or "))));
    };
    if ready.contains(&model) {
        return Ok(model);
    }
    if ready.is_empty() {
        return Err(Rejected::NotConfigured);
    }
    let names: Vec<&str> = ready.iter().map(|m| m.id()).collect();
    Err(invalid(format!(
        "`model` {} is not set up on this server; send {}",
        model.id(),
        names.join(" or ")
    )))
}

fn chosen_device(
    asked: Option<&str>,
    model: Model,
    media: &MediaConfig,
) -> Result<Device, Rejected> {
    match (asked, model) {
        (None | Some("gpu"), Model::Kandinsky | Model::KandinskyFlash) => Ok(Device::Gpu),
        (Some("cpu"), Model::Kandinsky | Model::KandinskyFlash) => {
            Err(invalid("Kandinsky runs on the gpu only"))
        }
        (None | Some("cpu"), Model::Winky(_)) => Ok(Device::Cpu),
        (Some("gpu"), Model::Winky(_)) => Err(invalid("Winky runs on the cpu only")),
        (None | Some("cpu"), Model::Esrgan) => Ok(Device::Cpu),
        (Some("gpu"), Model::Esrgan) if media.is_configured() => Ok(Device::Gpu),
        (Some("gpu"), Model::Esrgan) => {
            Err(invalid("`device` gpu needs an image model to be set up"))
        }
        (Some(_), _) => Err(invalid("`device` must be cpu or gpu")),
    }
}

fn chosen_creativity(asked: Option<&str>, model: Model) -> Result<u8, Rejected> {
    let Some(asked) = asked else {
        return Ok(DEFAULT_CREATIVITY);
    };
    if !matches!(model, Model::Kandinsky | Model::KandinskyFlash) {
        return Err(invalid(
            "`creativity` is only for the kandinsky-imagesr models",
        ));
    }
    match asked.parse::<u8>() {
        Ok(level) if level <= MAX_CREATIVITY => Ok(level),
        _ => Err(invalid(format!(
            "`creativity` must be a whole number from 0 to {MAX_CREATIVITY}"
        ))),
    }
}

/// Enlarges an opaque PNG, so that tests can stand in for the model. The answer is at `scale`
/// times the size or at four times; `enlarge` brings it to the size asked for.
pub(crate) trait Upscaler {
    fn upscale(&self, png: Bytes, scale: u32) -> impl Future<Output = Result<Bytes>> + Send;
}

/// `picture` at `scale` times its size, as a PNG, with its transparency if it had any.
pub(crate) async fn enlarge<U: Upscaler + Sync>(
    upscaler: &U,
    picture: Bytes,
    scale: u32,
) -> Result<Bytes> {
    let (opaque, alpha, size) = tokio::task::spawn_blocking(move || split(&picture)).await??;
    let answer = upscaler.upscale(opaque, scale).await?;
    let target = (size.0 * scale, size.1 * scale);
    tokio::task::spawn_blocking(move || join(&answer, alpha, target)).await?
}

/// The picture without transparency, as a PNG, the transparency it had, and its size.
fn split(data: &[u8]) -> Result<(Bytes, Option<GrayImage>, (u32, u32))> {
    let picture = image::load_from_memory(data)
        .context("the picture could not be read")?
        .into_rgba8();
    let transparent = picture.pixels().any(|p| p.0[3] != u8::MAX);
    let alpha = transparent.then(|| {
        GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
            Luma([picture.get_pixel(x, y).0[3]])
        })
    });
    let size = picture.dimensions();
    Ok((png(bled(&picture).into())?, alpha, size))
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

/// The model's answer at `size`, with the transparency put back.
fn join(answer: &[u8], alpha: Option<GrayImage>, size: (u32, u32)) -> Result<Bytes> {
    let mut picture = image::load_from_memory(answer)
        .context("the upscaled picture could not be read")?
        .into_rgb8();
    let (width, height) = size;
    if picture.dimensions() != size {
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
