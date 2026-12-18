use std::io::Cursor;

use axum::body::Bytes;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

use super::images::Rejected;
use super::reflection::prepare;
use crate::config::{MediaConfig, MediaModel, ReflectionConfig};

fn png(picture: DynamicImage) -> Bytes {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn photo() -> Bytes {
    png(RgbImage::from_pixel(32, 16, Rgb([90, 120, 200])).into())
}

fn media() -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        reflection: ReflectionConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            model_dir: Some("weights".into()),
            ..ReflectionConfig::default()
        },
        ..MediaConfig::default()
    }
}

fn form(picture: Bytes) -> Vec<(String, Bytes)> {
    vec![("image".into(), picture)]
}

#[test]
fn a_photograph_is_passed_on() {
    let checked = prepare(form(photo()), &media()).unwrap();
    assert_eq!(imagesize::blob_size(&checked).unwrap().width, 32);
}

#[test]
fn a_picture_with_an_opaque_alpha_channel_is_a_photograph() {
    let rgba = RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 255]));
    assert!(prepare(form(png(rgba.into())), &media()).is_ok());
}

#[test]
fn a_transparent_picture_is_refused() {
    let rgba = RgbaImage::from_pixel(8, 8, Rgba([1, 2, 3, 0]));
    let refused = prepare(form(png(rgba.into())), &media());
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("opaque")));
}

#[test]
fn exactly_one_picture_and_nothing_else_is_needed() {
    let two = vec![("image".into(), photo()), ("image".into(), photo())];
    let extra = vec![("image".into(), photo()), ("seed".into(), Bytes::from("1"))];
    for parts in [two, extra, Vec::new()] {
        assert!(matches!(
            prepare(parts, &media()),
            Err(Rejected::Invalid(_))
        ));
    }
}

#[test]
fn a_picture_that_is_too_large_is_refused() {
    let big = png(RgbImage::new(4200, 4200).into());
    let refused = prepare(form(big), &media());
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("too large")));
}

#[test]
fn without_settings_or_an_image_model_there_is_no_reflection_removal() {
    let mut no_images = media();
    no_images.models.clear();
    for media in [MediaConfig::default(), no_images] {
        let refused = prepare(form(photo()), &media);
        assert!(matches!(refused, Err(Rejected::NotConfigured)));
    }
}
