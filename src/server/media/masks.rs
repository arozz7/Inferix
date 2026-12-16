//! Edits limited to a masked area.
//!
//! The mask is OpenAI's: a picture the size of the one being edited, transparent where the
//! edit may happen. `sd-server` takes the opposite, white where it may paint. The model
//! also changes pixels outside its mask, so its answer is pasted into the original, and
//! everything outside the mask comes back exactly as it was sent.

use std::io::Cursor;

use anyhow::{Context, Result};
use axum::body::Bytes;
use base64::Engine;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgba, RgbaImage};
use serde_json::Value;

use super::images::{invalid, Rejected};

/// What is needed to put a model's answer back into the picture it was asked about.
#[derive(Debug, Clone)]
pub(crate) struct PasteBack {
    /// The picture as it was sent, upright, with any transparency it had.
    original: RgbaImage,
    /// 255 where the edit applies, 0 where the original stays.
    change: GrayImage,
}

impl PasteBack {
    /// Check `mask` against `picture`, the upright picture being edited.
    pub(super) fn new(picture: &Bytes, mask: &Bytes) -> Result<Self, Rejected> {
        // Sizes from the headers first, so that nothing large is decoded for a wrong mask.
        let size = imagesize::blob_size(mask)
            .map_err(|_| invalid("`mask` must be a PNG or WebP picture"))?;
        let shape =
            imagesize::blob_size(picture).map_err(|_| invalid("`image` could not be read"))?;
        let (width, height) = (shape.width, shape.height);
        if (size.width, size.height) != (width, height) {
            return Err(invalid(format!(
                "`mask` must be the size of the picture, {width}x{height}"
            )));
        }
        let mask = image::load_from_memory(mask)
            .map_err(|_| invalid("`mask` could not be read"))?
            .into_rgba8();
        let original = image::load_from_memory(picture)
            .map_err(|_| invalid("`image` could not be read"))?
            .into_rgba8();
        let (width, height) = original.dimensions();
        let change = GrayImage::from_fn(width, height, |x, y| {
            Luma([u8::MAX - mask.get_pixel(x, y).0[3]])
        });
        if change.pixels().all(|p| p.0[0] == 0) {
            return Err(invalid(
                "`mask` marks nothing: make it transparent where the picture should change",
            ));
        }
        Ok(Self { original, change })
    }

    /// The size of the picture being edited.
    pub(super) fn size(&self) -> (usize, usize) {
        (
            self.original.width() as usize,
            self.original.height() as usize,
        )
    }

    /// The mask as `sd-server` wants it, at the size the model works at, as base64.
    pub(super) fn model_mask(&self, width: u32, height: u32) -> Result<String, Rejected> {
        let mask = image::imageops::resize(&self.change, width, height, FilterType::Triangle);
        encode(mask.into()).map_err(|_| invalid("`mask` could not be read"))
    }

    /// `flat`, the picture as the model reads it, at the size the model works at, as base64.
    /// Stretched and not cropped, so that it lines up with the mask and with the way back.
    pub(super) fn model_picture(flat: &Bytes, width: u32, height: u32) -> Result<String, Rejected> {
        let unreadable = |_| invalid("`image` could not be read");
        let picture = image::load_from_memory(flat)
            .map_err(unreadable)?
            .resize_exact(width, height, FilterType::Lanczos3);
        encode(picture.into_rgb8().into()).map_err(|_| invalid("`image` could not be read"))
    }

    fn paste(&self, answer: &DynamicImage) -> RgbaImage {
        let (width, height) = self.original.dimensions();
        let answer = answer
            .resize_exact(width, height, FilterType::Lanczos3)
            .into_rgba8();
        RgbaImage::from_fn(width, height, |x, y| {
            let weight = u32::from(self.change.get_pixel(x, y).0[0]);
            let (old, new) = (self.original.get_pixel(x, y).0, answer.get_pixel(x, y).0);
            Rgba(std::array::from_fn(|c| {
                ((u32::from(new[c]) * weight + u32::from(old[c]) * (255 - weight) + 127) / 255)
                    as u8
            }))
        })
    }
}

fn encode(picture: DynamicImage) -> Result<String> {
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png.into_inner()))
}

/// Replace every picture of an image reply by the original with that picture pasted in
/// where the mask allows.
pub(crate) fn paste_reply(paste: &PasteBack, reply: &mut Value) -> Result<()> {
    let data = reply["data"]
        .as_array_mut()
        .context("the reply has no pictures")?;
    for item in data {
        let encoded = item["b64_json"].as_str().context("a picture has no data")?;
        let answer = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .context("a picture is not base64")?;
        let answer = image::load_from_memory(&answer).context("a picture could not be read")?;
        let result = paste.paste(&answer);
        item["width"] = result.width().into();
        item["height"] = result.height().into();
        item["b64_json"] = encode(result.into())?.into();
    }
    Ok(())
}
