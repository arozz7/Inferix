use std::io::Cursor;

use anyhow::Result;
use axum::body::Bytes;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use super::images::Rejected;
use super::upscale::{enlarge, prepare, Device, Upscaler};
use crate::config::{MediaConfig, MediaModel, UpscaleConfig};

fn png(picture: DynamicImage) -> Bytes {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

/// Stands in for the model: it refuses transparency and answers at four times the size.
struct Fake;

impl Upscaler for Fake {
    async fn times_four(&self, data: Bytes) -> Result<Bytes> {
        let picture = image::load_from_memory(&data)?;
        assert!(
            !picture.color().has_alpha(),
            "the model must get an opaque picture"
        );
        let big = picture.resize_exact(
            picture.width() * 4,
            picture.height() * 4,
            FilterType::Nearest,
        );
        Ok(png(big))
    }
}

/// Red on the left, invisible black on the right.
fn sprite() -> Bytes {
    let picture = RgbaImage::from_fn(16, 8, |x, _| {
        if x < 8 {
            Rgba([200, 30, 30, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    });
    png(picture.into())
}

async fn enlarged(picture: Bytes, scale: u32) -> DynamicImage {
    let out = enlarge(&Fake, picture, scale).await.unwrap();
    image::load_from_memory(&out).unwrap()
}

#[tokio::test]
async fn a_picture_comes_back_four_times_the_size() {
    let out = enlarged(sprite(), 4).await;
    assert_eq!((out.width(), out.height()), (64, 32));
}

#[tokio::test]
async fn twice_the_size_can_be_asked_for() {
    let out = enlarged(sprite(), 2).await;
    assert_eq!((out.width(), out.height()), (32, 16));
}

#[tokio::test]
async fn transparency_is_kept() {
    let out = enlarged(sprite(), 4).await.into_rgba8();
    assert_eq!(out.get_pixel(4, 16).0[3], 255);
    assert_eq!(out.get_pixel(60, 16).0[3], 0);
}

#[tokio::test]
async fn hidden_colour_does_not_darken_the_edge() {
    let out = enlarged(sprite(), 4).await.into_rgba8();
    let [r, ..] = out.get_pixel(33, 16).0;
    assert_eq!(r, 200);
}

#[tokio::test]
async fn an_opaque_picture_stays_opaque() {
    let opaque = imageops::crop_imm(
        &RgbaImage::from_pixel(4, 4, Rgba([9, 9, 9, 255])),
        0,
        0,
        4,
        4,
    )
    .to_image();
    let out = enlarged(png(opaque.into()), 4).await;
    assert!(!out.color().has_alpha());
}

fn media() -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        upscale: UpscaleConfig {
            sd_cli_path: Some("sd-cli".into()),
            model: Some("x4.pth".into()),
            ..UpscaleConfig::default()
        },
        ..MediaConfig::default()
    }
}

fn form(fields: &[(&str, &str)]) -> Vec<(String, Bytes)> {
    let mut parts = vec![("image".to_string(), sprite())];
    for (name, value) in fields {
        parts.push((name.to_string(), Bytes::from(value.to_string())));
    }
    parts
}

#[test]
fn a_bare_request_is_four_times_on_the_processor() {
    let job = prepare(form(&[]), &media()).unwrap();
    assert_eq!((job.scale, job.device), (4, Device::Cpu));
}

#[test]
fn scale_and_device_can_be_chosen() {
    let job = prepare(form(&[("scale", "2"), ("device", "gpu")]), &media()).unwrap();
    assert_eq!((job.scale, job.device), (2, Device::Gpu));
}

#[test]
fn wrong_fields_are_refused() {
    for fields in [[("scale", "3")], [("device", "tpu")], [("model", "x")]] {
        assert!(matches!(
            prepare(form(&fields), &media()),
            Err(Rejected::Invalid(_))
        ));
    }
}

#[test]
fn a_picture_that_is_too_large_is_refused() {
    let big = png(RgbaImage::new(1600, 1600).into());
    let refused = prepare(vec![("image".into(), big)], &media());
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("too large")));
}

#[test]
fn without_settings_there_is_no_upscaling() {
    let refused = prepare(form(&[]), &MediaConfig::default());
    assert!(matches!(refused, Err(Rejected::NotConfigured)));
}
