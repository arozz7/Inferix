//! Transparent pictures: what a request asks for, and what is done to the pictures.
//!
//! The image models make and read opaque pictures only. So a picture with transparency is
//! flattened before a model sees it, and a transparent result is cut out of the model's
//! opaque one afterwards.

use std::io::Cursor;

use anyhow::{Context, Result};
use axum::body::Bytes;
use base64::Engine;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};
use serde_json::Value;

use super::edits::{check_pictures, upright};
use super::images::{invalid, Rejected};
use crate::config::{BackgroundConfig, MediaConfig};

/// What a model is shown where a picture is transparent.
const BEHIND: u8 = 200;

/// The `background` field of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Background {
    Auto,
    Transparent,
    Opaque,
}

impl Background {
    /// Read the field, refusing `transparent` here if it could not be delivered.
    pub(super) fn parse(value: Option<&str>, config: &BackgroundConfig) -> Result<Self, Rejected> {
        match value {
            None | Some("auto") => Ok(Self::Auto),
            Some("opaque") => Ok(Self::Opaque),
            Some("transparent") if config.is_configured() => Ok(Self::Transparent),
            Some("transparent") => Err(invalid(
                "`background` transparent is not available: background removal is not set up \
                 on this server",
            )),
            Some(_) => Err(invalid("`background` must be auto, transparent or opaque")),
        }
    }
}

/// A picture as a model can read it.
pub(crate) struct Flat {
    pub picture: Bytes,
    pub was_transparent: bool,
}

/// `data` with anything transparent laid over plain grey. A picture without transparency
/// is passed on as it came.
pub(crate) fn flatten(data: Bytes) -> Result<Flat, Rejected> {
    // Only a picture whose header promises transparency is worth decoding.
    if !may_be_transparent(&data) {
        return Ok(Flat {
            picture: data,
            was_transparent: false,
        });
    }
    let unreadable = |_| invalid("`image` could not be read");
    let picture = image::load_from_memory(&data).map_err(unreadable)?;
    let opaque = |picture: &DynamicImage| {
        !picture.color().has_alpha() || picture.to_rgba8().pixels().all(|p| p.0[3] == u8::MAX)
    };
    if opaque(&picture) {
        return Ok(Flat {
            picture: data,
            was_transparent: false,
        });
    }
    let source = picture.into_rgba8();
    let flat = RgbImage::from_fn(source.width(), source.height(), |x, y| {
        let [r, g, b, a] = source.get_pixel(x, y).0;
        let over = |c: u8| {
            let (c, a, behind) = (u32::from(c), u32::from(a), u32::from(BEHIND));
            ((c * a + behind * (255 - a) + 127) / 255) as u8
        };
        Rgb([over(r), over(g), over(b)])
    });
    let mut png = Cursor::new(Vec::new());
    DynamicImage::from(flat)
        .write_to(&mut png, ImageFormat::Png)
        .map_err(unreadable)?;
    Ok(Flat {
        picture: png.into_inner().into(),
        was_transparent: true,
    })
}

fn may_be_transparent(data: &[u8]) -> bool {
    ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_decoder().ok())
        .is_some_and(|decoder| decoder.color_type().has_alpha())
}

/// The picture of a `/v1/images/background-removal` request, checked and upright.
pub(crate) fn prepare_cutout(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
) -> Result<Bytes, Rejected> {
    if !media.background.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut images = Vec::new();
    for (name, content) in parts {
        match name.as_str() {
            "image" => images.push(content),
            _ => return Err(invalid(format!("unknown field `{name}`; send `image`"))),
        }
    }
    if images.len() > 1 {
        return Err(invalid("send one `image` at a time"));
    }
    check_pictures(&images)?;
    let picture = images.pop().ok_or_else(|| invalid("`image` is required"))?;
    upright(picture, 0)
}

/// Cuts the subject out of a picture, so that tests can stand in for the model.
pub(crate) trait Cutter {
    /// The picture as a PNG, transparent around its subject.
    async fn cut(&self, picture: Bytes) -> Result<Bytes>;
}

/// Replace every picture of an image reply by its cut-out.
pub(crate) async fn cut_reply<C: Cutter>(cutter: &C, reply: &mut Value) -> Result<()> {
    let base64 = base64::engine::general_purpose::STANDARD;
    let data = reply["data"]
        .as_array_mut()
        .context("the reply has no pictures")?;
    for item in data {
        let encoded = item["b64_json"].as_str().context("a picture has no data")?;
        let picture = base64.decode(encoded).context("a picture is not base64")?;
        let cut = cutter.cut(picture.into()).await?;
        item["b64_json"] = base64.encode(cut).into();
    }
    Ok(())
}
