use std::io::Cursor;

use axum::body::Bytes;
use base64::Engine;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::json;

use super::edits::prepare_edit;
use super::images::{ImageJob, Rejected};
use super::masks::paste_reply;
use crate::config::{MediaConfig, MediaModel};

const W: u32 = 320;
const H: u32 = 240;

fn media() -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    }
}

fn encode(picture: impl Into<DynamicImage>) -> Bytes {
    let mut out = Cursor::new(Vec::new());
    picture.into().write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn red() -> Bytes {
    encode(RgbImage::from_pixel(W, H, Rgb([250, 0, 0])))
}

/// An OpenAI mask: opaque, except for the left half, which is to change.
fn left_half(width: u32, height: u32) -> Bytes {
    encode(RgbaImage::from_fn(width, height, |x, _| {
        Rgba([0, 0, 0, if x < width / 2 { 0 } else { 255 }])
    }))
}

fn edit(mask: Bytes, extra: &[(&str, &str)]) -> Result<ImageJob, Rejected> {
    let mut parts = vec![
        ("prompt".to_string(), Bytes::from_static(b"make it blue")),
        ("image".to_string(), red()),
        ("mask".to_string(), mask),
    ];
    for (name, value) in extra {
        parts.push((name.to_string(), Bytes::from(value.to_string())));
    }
    prepare_edit(parts, &media(), 7)
}

fn refusal(result: Result<ImageJob, Rejected>) -> String {
    match result {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn picture_of(encoded: &serde_json::Value) -> DynamicImage {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_str().unwrap())
        .unwrap();
    image::load_from_memory(&data).unwrap()
}

#[test]
fn a_masked_edit_starts_from_the_picture_with_the_mask_in_white() {
    let job = edit(left_half(W, H), &[]).unwrap();

    assert!(job.from_picture);
    assert!(job.paste.is_some());
    assert_eq!(job.body["denoising_strength"], 1.0);
    assert_eq!(job.body["init_images"].as_array().unwrap().len(), 1);
    // The picture is also a reference: without it the model ignores what surrounds the mask.
    assert_eq!(job.body["extra_images"].as_array().unwrap().len(), 1);
    let mask = picture_of(&job.body["mask"]).into_luma8();
    assert_eq!(mask.dimensions(), (job.width, job.height));
    assert_eq!(mask.get_pixel(2, 50).0, [255]);
    assert_eq!(mask.get_pixel(job.width - 3, 50).0, [0]);
}

#[test]
fn the_models_picture_has_sides_it_accepts_and_about_the_same_shape() {
    let job = edit(left_half(W, H), &[]).unwrap();

    assert_eq!((job.width % 16, job.height % 16), (0, 0));
    assert_eq!((job.width, job.height), (320, 240));
}

#[test]
fn a_strength_can_be_chosen() {
    let job = edit(left_half(W, H), &[("strength", "0.85")]).unwrap();

    let strength = job.body["denoising_strength"].as_f64().unwrap();
    assert!((strength - 0.85).abs() < 1e-6);
}

#[test]
fn an_edit_without_a_mask_has_nothing_to_paste() {
    let parts = vec![
        ("prompt".to_string(), Bytes::from_static(b"make it blue")),
        ("image".to_string(), red()),
    ];

    assert!(prepare_edit(parts, &media(), 7).unwrap().paste.is_none());
}

#[test]
fn a_size_cannot_be_chosen_with_a_mask() {
    let message = refusal(edit(left_half(W, H), &[("size", "512x512")]));

    assert!(message.contains("`size`"), "{message}");
}

#[test]
fn a_mask_must_be_the_size_of_the_picture() {
    let message = refusal(edit(left_half(100, 100), &[]));

    assert!(message.contains("320x240"), "{message}");
}

#[test]
fn a_mask_without_transparent_pixels_marks_nothing_and_is_refused() {
    let opaque = encode(RgbaImage::from_pixel(W, H, Rgba([0, 0, 0, 255])));
    assert!(refusal(edit(opaque, &[])).contains("transparent"));
    assert!(refusal(edit(red(), &[])).contains("transparent"));
}

#[test]
fn a_mask_that_is_not_a_picture_is_refused_and_so_are_two() {
    assert!(refusal(edit(Bytes::from_static(b"hello"), &[])).contains("`mask`"));
    let parts = vec![
        ("prompt".to_string(), Bytes::from_static(b"x")),
        ("image".to_string(), red()),
        ("mask".to_string(), left_half(W, H)),
        ("mask".to_string(), left_half(W, H)),
    ];
    assert!(refusal(prepare_edit(parts, &media(), 7)).contains("one `mask`"));
}

#[test]
fn outside_the_mask_the_reply_is_the_original_to_the_pixel() {
    let job = edit(left_half(W, H), &[]).unwrap();
    // What the model returned: all blue, and at another size.
    let blue = encode(RgbImage::from_pixel(160, 128, Rgb([0, 0, 250])));
    let encoded = base64::engine::general_purpose::STANDARD.encode(&blue);
    let mut reply =
        json!({"data": [{"b64_json": encoded, "seed": 7, "width": 160, "height": 128}]});

    paste_reply(job.paste.as_ref().unwrap(), &mut reply).unwrap();

    let result = picture_of(&reply["data"][0]["b64_json"]).into_rgba8();
    assert_eq!(result.dimensions(), (W, H));
    assert_eq!(
        (
            reply["data"][0]["width"].as_u64(),
            reply["data"][0]["height"].as_u64()
        ),
        (Some(u64::from(W)), Some(u64::from(H)))
    );
    for (x, _, pixel) in result.enumerate_pixels() {
        let expected = if x < W / 2 {
            [0, 0, 250, 255]
        } else {
            [250, 0, 0, 255]
        };
        assert_eq!(pixel.0, expected, "at x = {x}");
    }
    assert_eq!(reply["data"][0]["seed"], 7);
}

#[test]
fn a_cut_out_stays_cut_out_outside_the_mask() {
    let sprite = encode(RgbaImage::from_fn(W, H, |_, y| {
        Rgba([250, 0, 0, if y < H / 2 { 0 } else { 255 }])
    }));
    let parts = vec![
        ("prompt".to_string(), Bytes::from_static(b"make it blue")),
        ("image".to_string(), sprite),
        ("mask".to_string(), left_half(W, H)),
    ];
    let job = prepare_edit(parts, &media(), 7).unwrap();
    let blue = encode(RgbaImage::from_pixel(W, H, Rgba([0, 0, 250, 255])));
    let encoded = base64::engine::general_purpose::STANDARD.encode(&blue);
    let mut reply = json!({"data": [{"b64_json": encoded}]});

    paste_reply(job.paste.as_ref().unwrap(), &mut reply).unwrap();

    let result = picture_of(&reply["data"][0]["b64_json"]).into_rgba8();
    assert_eq!(result.get_pixel(W - 2, 2).0[3], 0);
    assert_eq!(result.get_pixel(W - 2, H - 2).0, [250, 0, 0, 255]);
    assert_eq!(result.get_pixel(2, 2).0, [0, 0, 250, 255]);
}
