//! The edit request: pictures and text fields from a multipart form.
//!
//! Everything is checked here, before the GPU changes hands: `sd-server` silently skips a
//! file it cannot decode, and a failed first job costs a reload of the language model.

use std::collections::HashMap;
use std::io::Cursor;

use axum::body::Bytes;
use base64::Engine;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use imagesize::ImageType;
use serde_json::{json, Value};

use super::cutout::flatten;
use super::images::{build, invalid, parse_size, ImageJob, ImageRequest, Rejected, SIDES};
use super::loras::LoraRequest;
use super::masks::PasteBack;
use crate::config::MediaConfig;

/// Most reference pictures in one request.
const MAX_PICTURES: usize = 4;
/// Largest picture `sd-server` will decode.
const MAX_PIXELS: usize = 64 * 1024 * 1024;
/// How far an edit may move from the picture it starts from. Below this `sd-server` has no
/// sampling step left to take with the fastest models.
const STRENGTHS: std::ops::RangeInclusive<f32> = 0.1..=1.0;
/// Area of a result whose size the client leaves to us.
const DEFAULT_AREA: f64 = 1024.0 * 1024.0;
/// The picture models work in steps of this many pixels.
const SIDE_STEP: u32 = 16;

/// Check the parts of an edit form and translate them. Each part is a field name and its
/// content.
pub(crate) fn prepare_edit(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
    random_seed: i64,
) -> Result<ImageJob, Rejected> {
    if !media.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut images = Vec::new();
    let mut masks = Vec::new();
    let mut fields = HashMap::new();
    for (name, content) in parts {
        match name.as_str() {
            "image" | "image[]" => images.push(content),
            "mask" => masks.push(content),
            _ => {
                let value = String::from_utf8(content.to_vec())
                    .map_err(|_| invalid(format!("`{name}` is not text")))?;
                fields.insert(name, value);
            }
        }
    }
    check_pictures(&images)?;
    if masks.len() > 1 {
        return Err(invalid("send one `mask`"));
    }
    let mut rotate = rotation(&mut fields)?;
    // The tag turns every picture; `rotate` only the one being edited, the first.
    let images = images
        .into_iter()
        .map(|data| upright(data, std::mem::take(&mut rotate)))
        .collect::<Result<Vec<_>, _>>()?;
    let paste = match (masks.pop(), images.first()) {
        (Some(mask), Some(picture)) => Some(PasteBack::new(picture, &mask)?),
        _ => None,
    };
    if paste.is_some() && fields.contains_key("size") {
        return Err(invalid(
            "`size` cannot be used with a `mask`: the result has the size of the picture",
        ));
    }
    // The models read opaque pictures only.
    let flat = images
        .into_iter()
        .map(flatten)
        .collect::<Result<Vec<_>, _>>()?;
    let cut_out = flat.first().is_some_and(|first| first.was_transparent);
    let images: Vec<Bytes> = flat.into_iter().map(|flat| flat.picture).collect();

    let size = match fields.remove("size") {
        Some(size) => size,
        None => {
            let original = match &paste {
                Some(paste) => paste.size(),
                None => first_size(&images)?,
            };
            let (width, height) = fit(original);
            format!("{width}x{height}")
        }
    };
    let strength = number::<f32>(&mut fields, "strength")?;
    // A masked edit always starts from the picture, by default all the way from noise.
    let strength = strength.or(paste.as_ref().map(|_| 1.0));
    let start = match strength {
        None => None,
        Some(strength) if STRENGTHS.contains(&strength) => {
            let (width, height) = parse_size(Some(&size))?;
            let picture = match (&paste, images.first()) {
                (Some(_), Some(first)) => PasteBack::model_picture(first, width, height)?,
                _ => starting_picture(&images, width, height)?,
            };
            Some((strength, picture))
        }
        Some(_) => return Err(invalid("`strength` must be from 0.1 to 1")),
    };
    let request = ImageRequest {
        prompt: fields.remove("prompt").unwrap_or_default(),
        model: fields.remove("model"),
        negative_prompt: fields.remove("negative_prompt"),
        n: number(&mut fields, "n")?,
        steps: number(&mut fields, "steps")?,
        guidance_scale: number(&mut fields, "guidance_scale")?,
        seed: number(&mut fields, "seed")?,
        response_format: fields.remove("response_format"),
        size: Some(size),
        background: fields.remove("background"),
        tileable: false,
        lora: lora(&mut fields)?,
    };
    // An edit of a cut-out stays one, unless the request says otherwise.
    let keep_cut_out = cut_out
        && media.background.is_configured()
        && matches!(request.background.as_deref(), None | Some("auto"));
    let mut job = build(request, media, random_seed)?;
    job.transparent |= keep_cut_out;
    if let Some((strength, picture)) = start {
        job.body = from_picture_body(&job, strength, &picture, &images);
        job.from_picture = true;
        if let Some(paste) = &paste {
            job.body["mask"] = paste.model_mask(job.width, job.height)?.into();
        }
    }
    job.paste = paste;
    job.images = images;
    Ok(job)
}

/// There must be a picture, and every upload must be one.
pub(super) fn check_pictures(images: &[Bytes]) -> Result<(), Rejected> {
    if images.is_empty() {
        return Err(invalid("`image` is required"));
    }
    if images.len() > MAX_PICTURES {
        return Err(invalid(format!("at most {MAX_PICTURES} pictures")));
    }
    images
        .iter()
        .try_for_each(|data| check_picture(data, "`image`"))
}

/// One upload must be a picture of a sane size. `field` names it in the refusal.
pub(super) fn check_picture(data: &[u8], field: &str) -> Result<(), Rejected> {
    let known = matches!(
        imagesize::image_type(data),
        Ok(ImageType::Png | ImageType::Jpeg | ImageType::Webp)
    );
    let size = imagesize::blob_size(data)
        .ok()
        .filter(|size| known && size.width > 0 && size.height > 0)
        .ok_or_else(|| invalid(format!("{field} must be a PNG, JPEG or WebP picture")))?;
    if size.width.saturating_mul(size.height) > MAX_PIXELS {
        return Err(invalid(format!("{field} must not be over 64 megapixels")));
    }
    Ok(())
}

fn first_size(images: &[Bytes]) -> Result<(usize, usize), Rejected> {
    images
        .first()
        .and_then(|data| imagesize::blob_size(data).ok())
        .map(|size| (size.width, size.height))
        .ok_or_else(|| invalid("`image` is required"))
}

/// The request for an edit that starts from a picture. The pictures are fields of their
/// own: `sd-server` reads settings out of the prompt with a pattern match that fails on
/// anything as long as a large picture.
fn from_picture_body(job: &ImageJob, strength: f32, picture: &str, images: &[Bytes]) -> Value {
    let references: Vec<String> = images.iter().map(|data| base64(data)).collect();
    let mut body = json!({
        "prompt": job.body["prompt"],
        "width": job.width,
        "height": job.height,
        "batch_size": job.body["n"],
        "init_images": [picture],
        "denoising_strength": strength,
        "extra_images": references,
    });
    if let Some(lora) = job.body.get("lora") {
        body["lora"] = lora.clone();
    }
    body
}

/// The `lora` and `lora_strength` fields.
fn lora(fields: &mut HashMap<String, String>) -> Result<Option<LoraRequest>, Rejected> {
    let strength = number::<f32>(fields, "lora_strength")?;
    match fields.remove("lora") {
        Some(name) => Ok(Some(LoraRequest { name, strength })),
        None if strength.is_some() => Err(invalid("`lora_strength` needs a `lora`")),
        None => Ok(None),
    }
}

fn base64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// The `rotate` field, in degrees clockwise.
fn rotation(fields: &mut HashMap<String, String>) -> Result<u16, Rejected> {
    match number::<u16>(fields, "rotate") {
        Ok(None) => Ok(0),
        Ok(Some(degrees @ (0 | 90 | 180 | 270))) => Ok(degrees),
        _ => Err(invalid("`rotate` must be 0, 90, 180 or 270")),
    }
}

/// A picture the right way up, turned by `rotate` degrees more.
///
/// Phones store a photograph as the sensor saw it, with a tag saying how to turn it, which
/// `sd-server` does not read. A picture that has to be turned is sent on as PNG; any other
/// is passed on as it came.
pub(super) fn upright(data: Bytes, rotate: u16) -> Result<Bytes, Rejected> {
    let tag = orientation_tag(&data);
    if tag == Orientation::NoTransforms && rotate == 0 {
        return Ok(data);
    }
    let mut picture = decode(&data)?;
    picture.apply_orientation(tag);
    let picture = match rotate {
        90 => picture.rotate90(),
        180 => picture.rotate180(),
        270 => picture.rotate270(),
        _ => picture,
    };
    Ok(png(&picture)?.into())
}

/// The turn a picture's tag asks for.
fn orientation_tag(data: &[u8]) -> Orientation {
    ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_decoder().ok())
        .and_then(|mut decoder| decoder.orientation().ok())
        .unwrap_or(Orientation::NoTransforms)
}

/// The first picture, cut and scaled to the result's size, as base64.
fn starting_picture(images: &[Bytes], width: u32, height: u32) -> Result<String, Rejected> {
    let first = images
        .first()
        .ok_or_else(|| invalid("`image` is required"))?;
    let picture = decode(first)?.resize_to_fill(width, height, FilterType::Lanczos3);
    let picture = DynamicImage::from(picture.into_rgb8());
    Ok(base64(&png(&picture)?))
}

fn unreadable<E>(_: E) -> Rejected {
    invalid("`image` could not be read")
}

fn decode(data: &[u8]) -> Result<DynamicImage, Rejected> {
    image::load_from_memory(data).map_err(unreadable)
}

fn png(picture: &DynamicImage) -> Result<Vec<u8>, Rejected> {
    let mut png = Cursor::new(Vec::new());
    picture
        .write_to(&mut png, ImageFormat::Png)
        .map_err(unreadable)?;
    Ok(png.into_inner())
}

/// The result size for a picture of this size: the same shape, no larger than about a
/// megapixel, with sides `sd-server` accepts.
fn fit((width, height): (usize, usize)) -> (u32, u32) {
    let (width, height) = (width as f64, height as f64);
    let longest = f64::from(*SIDES.end());
    let scale = (DEFAULT_AREA / (width * height))
        .sqrt()
        .min(longest / width)
        .min(longest / height)
        .min(1.0);
    let side = |pixels: f64| {
        let steps = (pixels * scale / f64::from(SIDE_STEP)).round() as u32;
        (steps * SIDE_STEP).clamp(*SIDES.start(), *SIDES.end())
    };
    (side(width), side(height))
}

fn number<T: std::str::FromStr>(
    fields: &mut HashMap<String, String>,
    name: &str,
) -> Result<Option<T>, Rejected> {
    fields
        .remove(name)
        .map(|value| {
            value
                .trim()
                .parse()
                .map_err(|_| invalid(format!("`{name}` must be a number")))
        })
        .transpose()
}
