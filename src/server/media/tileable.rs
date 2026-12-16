//! Textures that repeat without seams.
//!
//! The image models cannot make one directly, so a generated picture is repaired: its
//! lighting is evened out, then each seam is moved to the middle, covered with real texture
//! from elsewhere in the picture and inpainted. The texture matters: the model is also shown
//! the picture as a reference, and copies whatever is left under the mask.

use std::io::Cursor;

use anyhow::{Context, Result};
use base64::Engine;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage};
use serde_json::{json, Value};

/// Core and feather of the repair over a straight seam, as parts of the side it crosses.
const BAND: (f32, f32) = (0.07, 0.06);
/// Core and feather of the last repair, round, where the two seams met the edges.
const SPOT: (f32, f32) = (0.14, 0.07);
/// Mask values up to this leave a pixel alone, for choosing texture.
const UNTOUCHED: u8 = 12;

/// What the repairs need from the image model.
pub(crate) trait Painter {
    /// A new picture for a generation `body`, in the shape of an OpenAI image reply.
    async fn generate(&self, body: &Value) -> Result<Value>;
    /// A picture inpainted for an `img2img` `body`, in the same shape.
    async fn inpaint(&self, body: &Value) -> Result<Value>;
}

/// Generate a picture for `body` and make it tileable. The answer is an OpenAI image reply.
pub(crate) async fn make<P: Painter>(painter: &P, body: &Value) -> Result<Value> {
    let first = painter.generate(body).await?;
    let mut picture = blocking(move || Ok(even_light(&picture_of(&first)?))).await?;
    let (width, height) = picture.dimensions();
    let (half_x, half_y) = (width / 2, height / 2);
    let repairs = [
        ((half_x, 0), band(width, height, true)),
        ((0, half_y), band(width, height, false)),
        ((half_x, 0), spot(width, height)),
    ];
    for ((dx, dy), mask) in repairs {
        let asked = body.clone();
        let (start, mask, request) = blocking(move || {
            let start = cover(&roll(&picture, dx, dy), &mask);
            let request = inpaint_body(&asked, &start, &mask)?;
            Ok((start, mask, request))
        })
        .await?;
        let answer = painter.inpaint(&request).await?;
        picture = blocking(move || Ok(blend(&start, &picture_of(&answer)?, &mask))).await?;
    }
    let encoded = blocking(move || encode(roll(&picture, 0, height - half_y).into())).await?;
    Ok(json!({ "created": now(), "data": [{ "b64_json": encoded }] }))
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work).await?
}

fn picture_of(reply: &Value) -> Result<RgbImage> {
    let encoded = reply["data"][0]["b64_json"]
        .as_str()
        .context("sd-server returned no image")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .context("the picture is not base64")?;
    Ok(image::load_from_memory(&bytes)
        .context("the picture could not be read")?
        .into_rgb8())
}

fn encode(picture: DynamicImage) -> Result<String> {
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png.into_inner()))
}

/// An inpainting request with the prompt, and any LoRA, of the generation `asked` for.
fn inpaint_body(asked: &Value, start: &RgbImage, mask: &GrayImage) -> Result<Value> {
    let picture = encode(start.clone().into())?;
    let mut body = json!({
        "prompt": asked["prompt"],
        "width": start.width(),
        "height": start.height(),
        "batch_size": 1,
        "init_images": [picture],
        "denoising_strength": 1.0,
        "extra_images": [picture],
        "mask": encode(mask.clone().into())?,
    });
    if let Some(lora) = asked.get("lora") {
        body["lora"] = lora.clone();
    }
    Ok(body)
}

/// `picture` moved right and down, what leaves on one side coming back on the other.
pub(super) fn roll(picture: &RgbImage, dx: u32, dy: u32) -> RgbImage {
    let (width, height) = picture.dimensions();
    RgbImage::from_fn(width, height, |x, y| {
        *picture.get_pixel((x + width - dx) % width, (y + height - dy) % height)
    })
}

fn ramp(distance: f32, (core, feather): (f32, f32)) -> Luma<u8> {
    let weight = ((core + feather - distance) / feather).clamp(0.0, 1.0);
    Luma([(weight * 255.0).round() as u8])
}

/// How far pixel `i` of `side` is from the middle, as a part of the side.
fn from_middle(i: u32, side: u32) -> f32 {
    (i as f32 - (side as f32 - 1.0) / 2.0).abs() / side as f32
}

/// The mask over a seam through the middle: white where the model may paint.
pub(super) fn band(width: u32, height: u32, upright: bool) -> GrayImage {
    GrayImage::from_fn(width, height, |x, y| {
        let distance = if upright {
            from_middle(x, width)
        } else {
            from_middle(y, height)
        };
        ramp(distance, BAND)
    })
}

pub(super) fn spot(width: u32, height: u32) -> GrayImage {
    GrayImage::from_fn(width, height, |x, y| {
        ramp(from_middle(x, width).hypot(from_middle(y, height)), SPOT)
    })
}

/// `picture` without its slow changes in brightness, which no seam repair can hide.
pub(super) fn even_light(picture: &RgbImage) -> RgbImage {
    let (width, height) = picture.dimensions();
    let grey = GrayImage::from_fn(width, height, |x, y| {
        let [r, g, b] = picture.get_pixel(x, y).0;
        Luma([((u16::from(r) + u16::from(g) + u16::from(b)) / 3) as u8])
    });
    // Blurred small and scaled back up: the same result as a very wide blur, much faster.
    let small = imageops::resize(
        &grey,
        (width / 8).max(1),
        (height / 8).max(1),
        FilterType::Triangle,
    );
    let sigma = width.min(height) as f32 / 64.0;
    let light = imageops::resize(
        &imageops::blur(&small, sigma),
        width,
        height,
        FilterType::Triangle,
    );
    let mean =
        light.pixels().map(|p| f64::from(p.0[0]) + 1.0).sum::<f64>() / f64::from(width * height);
    RgbImage::from_fn(width, height, |x, y| {
        let gain = mean / (f64::from(light.get_pixel(x, y).0[0]) + 1.0);
        Rgb(picture
            .get_pixel(x, y)
            .0
            .map(|c| (f64::from(c) * gain).round().clamp(0.0, 255.0) as u8))
    })
}

/// `picture` with the masked area covered by the best-fitting texture from elsewhere in it.
pub(super) fn cover(picture: &RgbImage, mask: &GrayImage) -> RgbImage {
    match best_shift(picture, mask) {
        Some((dx, dy)) => blend(picture, &roll(picture, dx, dy), mask),
        None => picture.clone(),
    }
}

/// The shift of `picture` that best continues what is around the masked area, among those
/// that do not copy from the masked area itself.
fn best_shift(picture: &RgbImage, mask: &GrayImage) -> Option<(u32, u32)> {
    let (width, height) = picture.dimensions();
    let painted = |x: u32, y: u32| mask.get_pixel(x % width, y % height).0[0] > UNTOUCHED;
    let reach = (width.min(height) / 20).max(2);
    let mut ring = Vec::new();
    let mut inside = Vec::new();
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            if mask.get_pixel(x, y).0[0] > 127 {
                inside.push((x, y));
            }
            let near = painted(x + reach, y)
                || painted(x + width - reach, y)
                || painted(x, y + reach)
                || painted(x, y + height - reach);
            if near && !painted(x, y) {
                ring.push((x, y));
            }
        }
    }
    let step = (width.min(height) / 64).max(2) as usize;
    let mut best: Option<((u32, u32), u64)> = None;
    for dy in (0..height).step_by(step) {
        for dx in (0..width).step_by(step) {
            let from = |x: u32, y: u32| ((x + width - dx) % width, (y + height - dy) % height);
            let copied = inside
                .iter()
                .filter(|&&(x, y)| {
                    let (sx, sy) = from(x, y);
                    painted(sx, sy)
                })
                .count();
            if copied * 50 > inside.len() {
                continue;
            }
            let cost: u64 = ring
                .iter()
                .map(|&(x, y)| {
                    let (sx, sy) = from(x, y);
                    let (a, b) = (picture.get_pixel(x, y).0, picture.get_pixel(sx, sy).0);
                    (0..3).map(|c| u64::from(a[c].abs_diff(b[c]))).sum::<u64>()
                })
                .sum();
            if best.is_none_or(|(_, lowest)| cost < lowest) {
                best = Some(((dx, dy), cost));
            }
        }
    }
    best.map(|(shift, _)| shift)
}

/// `over` where the mask is white, `under` where it is black.
pub(super) fn blend(under: &RgbImage, over: &RgbImage, mask: &GrayImage) -> RgbImage {
    let (width, height) = under.dimensions();
    let resized;
    let over = if over.dimensions() == (width, height) {
        over
    } else {
        resized = imageops::resize(over, width, height, FilterType::Lanczos3);
        &resized
    };
    RgbImage::from_fn(width, height, |x, y| {
        let weight = u32::from(mask.get_pixel(x, y).0[0]);
        let (old, new) = (under.get_pixel(x, y).0, over.get_pixel(x, y).0);
        Rgb(std::array::from_fn(|c| {
            ((u32::from(new[c]) * weight + u32::from(old[c]) * (255 - weight) + 127) / 255) as u8
        }))
    })
}
