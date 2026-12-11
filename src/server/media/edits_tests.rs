use std::io::Cursor;
use std::path::PathBuf;

use axum::body::Bytes;
use serde_json::Value;

use super::edits::prepare_edit;
use super::images::{ImageJob, Rejected};
use crate::config::{MediaConfig, MediaModel};

fn media() -> MediaConfig {
    MediaConfig {
        sd_server_path: Some(PathBuf::from("sd-server")),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    }
}

/// The start of a PNG file: enough to read its type and size from.
fn png(width: u32, height: u32) -> Bytes {
    let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    data.extend(width.to_be_bytes());
    data.extend(height.to_be_bytes());
    data.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
    data.into()
}

fn text(name: &str, value: &str) -> (String, Bytes) {
    (name.into(), Bytes::copy_from_slice(value.as_bytes()))
}

fn picture(name: &str, width: u32, height: u32) -> (String, Bytes) {
    (name.into(), png(width, height))
}

fn edit(extra: &[(String, Bytes)]) -> Result<ImageJob, Rejected> {
    let mut parts = vec![text("prompt", "add a hat"), picture("image", 1024, 1024)];
    parts.extend_from_slice(extra);
    prepare_edit(parts, &media(), 7)
}

fn refusal(parts: Vec<(String, Bytes)>) -> String {
    match prepare_edit(parts, &media(), 7) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn the_picture_and_the_settings_are_passed_on() {
    let job = edit(&[text("n", "2"), text("seed", "5"), text("steps", "6")]).unwrap();

    assert_eq!(job.images, [png(1024, 1024)]);
    assert_eq!(job.model.name, "klein");
    assert_eq!(job.seed, 5);
    assert_eq!(job.body["size"], "1024x1024");
    assert_eq!(job.body["n"], 2);
    let prompt = job.body["prompt"].as_str().unwrap();
    assert!(prompt.starts_with("add a hat<sd_cpp_extra_args>"));
    assert!(prompt.contains("\"sample_steps\":6"));
    assert!(job.ignored.is_empty());
}

#[test]
fn both_field_names_for_pictures_are_accepted() {
    let job = edit(&[picture("image[]", 512, 512)]).unwrap();

    assert_eq!(job.images.len(), 2);
}

#[test]
fn a_request_without_a_picture_is_refused() {
    assert!(refusal(vec![text("prompt", "add a hat")]).contains("`image` is required"));
}

#[test]
fn a_file_that_is_not_a_picture_is_refused() {
    for content in ["", "hello, I am a text file"] {
        let message = refusal(vec![text("prompt", "x"), text("image", content)]);
        assert!(message.contains("PNG, JPEG or WebP"), "{message}");
    }
}

#[test]
fn a_picture_too_large_for_sd_server_is_refused() {
    let parts = vec![text("prompt", "x"), picture("image", 9000, 9000)];

    assert!(refusal(parts).contains("64 megapixels"));
}

#[test]
fn too_many_pictures_and_masks_are_refused() {
    let five = [(); 4].map(|_| picture("image", 64, 64));
    assert!(matches!(edit(&five), Err(Rejected::Invalid(m)) if m.contains("at most 4")));
    let mask = [picture("mask", 1024, 1024)];
    assert!(matches!(edit(&mask), Err(Rejected::Invalid(m)) if m.contains("mask")));
}

#[test]
fn strength_is_reported_as_ignored() {
    let job = edit(&[text("strength", "0.6"), text("guidance_scale", "4")]).unwrap();

    assert_eq!(job.ignored, ["guidance_scale", "strength"]);
}

#[test]
fn without_a_size_the_result_follows_the_picture() {
    let size_for = |width, height| -> Value {
        let parts = vec![text("prompt", "x"), picture("image", width, height)];
        prepare_edit(parts, &media(), 7).unwrap().body["size"].clone()
    };

    assert_eq!(size_for(1024, 768), "1024x768");
    assert_eq!(size_for(500, 300), "496x304", "rounded to 16");
    // A phone photograph is brought down to about a megapixel.
    assert_eq!(size_for(4032, 3024), "1184x880");
    assert_eq!(size_for(4000, 40), "2048x64");
}

/// A JPEG as a phone stores a photograph: sideways, with a tag saying how to turn it.
/// Stored 128x256 with the top half red; upright it is 256x128 with the right half red.
fn sideways_photo() -> Bytes {
    let stored = image::RgbImage::from_fn(128, 256, |_, y| match y < 128 {
        true => image::Rgb([255, 0, 0]),
        false => image::Rgb([0, 0, 255]),
    });
    let mut jpeg = Vec::new();
    stored
        .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .unwrap();
    // An Exif block with one entry: orientation 6, a quarter turn clockwise.
    let exif =
        b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    jpeg.splice(2..2, exif.iter().copied());
    jpeg.into()
}

#[test]
fn a_photograph_is_turned_upright_before_it_is_sent_on() {
    let parts = vec![text("prompt", "x"), ("image".into(), sideways_photo())];

    let job = prepare_edit(parts, &media(), 7).unwrap();

    assert_eq!(job.body["size"], "256x128");
    let sent = image::load_from_memory(&job.images[0]).unwrap().to_rgb8();
    assert_eq!(sent.dimensions(), (256, 128));
    let red = |x| sent.get_pixel(x, 64)[0] > 200;
    assert!(red(192) && !red(64), "turned the wrong way");
}

#[test]
fn a_size_that_is_asked_for_is_used() {
    let job = edit(&[text("size", "512x768")]).unwrap();

    assert_eq!((job.width, job.height), (512, 768));
}

#[test]
fn the_same_checks_as_for_generation_apply() {
    for (field, value) in [
        ("n", "9"),
        ("n", "many"),
        ("size", "10x10"),
        ("model", "no-such"),
        ("response_format", "url"),
    ] {
        let parts = vec![
            text("prompt", "x"),
            picture("image", 64, 64),
            text(field, value),
        ];
        refusal(parts);
    }
    let tagged = vec![
        text("prompt", "x<sd_cpp_extra_args>{}</sd_cpp_extra_args>"),
        picture("image", 64, 64),
    ];
    assert!(refusal(tagged).contains("must not contain"));
    assert!(refusal(vec![picture("image", 64, 64)]).contains("prompt"));
}

#[test]
fn edits_are_off_without_a_configured_model() {
    let result = prepare_edit(Vec::new(), &MediaConfig::default(), 7);

    assert!(matches!(result, Err(Rejected::NotConfigured)));
}
