//! The edit request: pictures and text fields from a multipart form.
//!
//! Everything is checked here, before the GPU changes hands: `sd-server` silently skips a
//! file it cannot decode, and a failed first job costs a reload of the language model.

use std::collections::HashMap;

use axum::body::Bytes;
use imagesize::ImageType;

use super::images::{build, invalid, ImageJob, ImageRequest, Rejected, SIDES};
use crate::config::MediaConfig;

/// Most reference pictures in one request.
const MAX_PICTURES: usize = 4;
/// Largest picture `sd-server` will decode.
const MAX_PIXELS: usize = 64 * 1024 * 1024;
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
    let mut fields = HashMap::new();
    for (name, content) in parts {
        match name.as_str() {
            "image" | "image[]" => images.push(content),
            "mask" => return Err(invalid("`mask` is not supported yet")),
            _ => {
                let value = String::from_utf8(content.to_vec())
                    .map_err(|_| invalid(format!("`{name}` is not text")))?;
                fields.insert(name, value);
            }
        }
    }
    let size = check_pictures(&images)?;

    let strength = number::<f32>(&mut fields, "strength")?;
    let request = ImageRequest {
        prompt: fields.remove("prompt").unwrap_or_default(),
        model: fields.remove("model"),
        negative_prompt: fields.remove("negative_prompt"),
        n: number(&mut fields, "n")?,
        steps: number(&mut fields, "steps")?,
        guidance_scale: number(&mut fields, "guidance_scale")?,
        seed: number(&mut fields, "seed")?,
        response_format: fields.remove("response_format"),
        size: Some(fields.remove("size").unwrap_or_else(|| {
            let (width, height) = fit(size);
            format!("{width}x{height}")
        })),
    };
    let mut job = build(request, media, random_seed)?;
    // The reference-picture route of `sd-server` has no strength setting.
    if strength.is_some() {
        job.ignored.push("strength");
    }
    job.images = images;
    Ok(job)
}

/// Every upload must be a picture. Returns the size of the first.
fn check_pictures(images: &[Bytes]) -> Result<(usize, usize), Rejected> {
    if images.len() > MAX_PICTURES {
        return Err(invalid(format!("at most {MAX_PICTURES} pictures")));
    }
    let mut first = None;
    for data in images {
        let known = matches!(
            imagesize::image_type(data),
            Ok(ImageType::Png | ImageType::Jpeg | ImageType::Webp)
        );
        let size = imagesize::blob_size(data)
            .ok()
            .filter(|size| known && size.width > 0 && size.height > 0)
            .ok_or_else(|| invalid("`image` must be a PNG, JPEG or WebP picture"))?;
        if size.width.saturating_mul(size.height) > MAX_PIXELS {
            return Err(invalid("`image` must not be over 64 megapixels"));
        }
        first.get_or_insert((size.width, size.height));
    }
    first.ok_or_else(|| invalid("`image` is required"))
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
