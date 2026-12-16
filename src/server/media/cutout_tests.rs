use std::io::Cursor;
use std::sync::Mutex;

use anyhow::{bail, Result};
use axum::body::Bytes;
use base64::Engine;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::json;

use super::cutout::{cut_reply, flatten, prepare_cutout, Cutter};
use super::edits::prepare_edit;
use super::images::{prepare, Rejected};
use crate::config::{MediaConfig, MediaModel};

fn media(background: bool) -> MediaConfig {
    let mut media = MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    };
    if background {
        media.background.python = Some("python".into());
        media.background.model = Some("model.onnx".into());
    }
    media
}

fn png(alpha: u8) -> Bytes {
    let picture = DynamicImage::from(RgbaImage::from_pixel(64, 64, Rgba([250, 0, 0, alpha])));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn generation(background: Option<&str>, configured: bool) -> Result<bool, Rejected> {
    let mut body = json!({"prompt": "a potion"});
    if let Some(value) = background {
        body["background"] = json!(value);
    }
    prepare(body.to_string().as_bytes(), &media(configured), 1).map(|job| job.transparent)
}

fn edit(alpha: u8, background: Option<&str>, configured: bool) -> Result<bool, Rejected> {
    let mut parts = vec![
        ("image".to_string(), png(alpha)),
        ("prompt".to_string(), Bytes::from_static(b"make it blue")),
    ];
    if let Some(value) = background {
        parts.push(("background".to_string(), Bytes::from(value.to_string())));
    }
    prepare_edit(parts, &media(configured), 1).map(|job| job.transparent)
}

#[test]
fn a_generation_is_opaque_unless_transparent_is_asked_for() {
    assert_eq!(generation(None, true), Ok(false));
    assert_eq!(generation(Some("auto"), true), Ok(false));
    assert_eq!(generation(Some("opaque"), true), Ok(false));
    assert_eq!(generation(Some("transparent"), true), Ok(true));
}

#[test]
fn transparent_is_refused_before_any_gpu_work_when_it_is_not_set_up() {
    for result in [
        generation(Some("transparent"), false),
        edit(255, Some("transparent"), false),
    ] {
        let Err(Rejected::Invalid(message)) = result else {
            panic!("must be refused");
        };
        assert!(message.contains("not set up"), "{message}");
    }
}

#[test]
fn an_unknown_background_is_refused() {
    let Err(Rejected::Invalid(message)) = generation(Some("plaid"), true) else {
        panic!("must be refused");
    };
    assert!(message.contains("`background`"), "{message}");
}

#[test]
fn an_edit_of_a_cut_out_stays_cut_out_unless_told_otherwise() {
    assert_eq!(edit(0, None, true), Ok(true));
    assert_eq!(edit(0, Some("opaque"), true), Ok(false));
    assert_eq!(edit(255, None, true), Ok(false));
    assert_eq!(edit(255, Some("transparent"), true), Ok(true));
    assert_eq!(edit(0, None, false), Ok(false));
}

#[test]
fn the_model_is_shown_transparent_areas_as_plain_grey() {
    let flat = flatten(png(0)).unwrap();
    let picture = image::load_from_memory(&flat.picture).unwrap();

    assert!(flat.was_transparent);
    assert!(!picture.color().has_alpha());
    assert_eq!(picture.into_rgb8().get_pixel(5, 5).0, [200, 200, 200]);
}

#[test]
fn an_opaque_picture_is_passed_on_as_it_came() {
    let original = png(255);
    let flat = flatten(original.clone()).unwrap();

    assert!(!flat.was_transparent);
    assert_eq!(flat.picture, original);
}

#[test]
fn a_cutout_request_needs_one_picture_and_a_configured_server() {
    let part = |name: &str| (name.to_string(), png(255));

    assert!(prepare_cutout(vec![part("image")], &media(true)).is_ok());
    assert_eq!(
        prepare_cutout(vec![part("image")], &media(false)),
        Err(Rejected::NotConfigured)
    );
    for parts in [
        vec![],
        vec![part("image"), part("image")],
        vec![part("picture")],
        vec![("image".to_string(), Bytes::from_static(b"not a picture"))],
    ] {
        assert!(matches!(
            prepare_cutout(parts, &media(true)),
            Err(Rejected::Invalid(_))
        ));
    }
}

/// A cutter that records what it was given and answers with a fixed picture.
struct Fake {
    seen: Mutex<Vec<Bytes>>,
    fail: bool,
}

impl Cutter for Fake {
    async fn cut(&self, picture: Bytes) -> Result<Bytes> {
        self.seen.lock().unwrap().push(picture);
        if self.fail {
            bail!("no");
        }
        Ok(png(7))
    }
}

fn encoded(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

#[tokio::test]
async fn every_picture_of_a_reply_is_cut_out_and_the_rest_is_kept() {
    let fake = Fake {
        seen: Mutex::new(Vec::new()),
        fail: false,
    };
    let mut reply = json!({"model": "klein", "data": [
        {"b64_json": encoded(&png(255)), "seed": 1},
        {"b64_json": encoded(&png(255)), "seed": 2},
    ]});

    cut_reply(&fake, &mut reply).await.unwrap();

    assert_eq!(fake.seen.lock().unwrap().len(), 2);
    assert_eq!(reply["data"][0]["b64_json"], encoded(&png(7)));
    assert_eq!(reply["data"][1]["b64_json"], encoded(&png(7)));
    assert_eq!(reply["data"][1]["seed"], 2);
    assert_eq!(reply["model"], "klein");
}

#[tokio::test]
async fn a_picture_that_cannot_be_cut_out_fails_the_reply() {
    let fake = Fake {
        seen: Mutex::new(Vec::new()),
        fail: true,
    };
    let mut reply = json!({"data": [{"b64_json": encoded(&png(255))}]});

    assert!(cut_reply(&fake, &mut reply).await.is_err());
}

/// Runs the real script and model. Needs `INFERIX_TEST_BG_PYTHON` and
/// `INFERIX_TEST_BG_MODEL`: `cargo test real_cutout -- --ignored`.
#[tokio::test]
#[ignore = "needs Python with onnxruntime and the model"]
async fn real_cutout_returns_a_png_with_transparent_pixels() {
    let (Ok(python), Ok(model), Ok(picture)) = (
        std::env::var("INFERIX_TEST_BG_PYTHON"),
        std::env::var("INFERIX_TEST_BG_MODEL"),
        std::env::var("INFERIX_TEST_BG_PICTURE"),
    ) else {
        panic!("set INFERIX_TEST_BG_PYTHON, INFERIX_TEST_BG_MODEL and INFERIX_TEST_BG_PICTURE");
    };
    let mut config = media(false).background;
    config.python = Some(python.into());
    config.model = Some(model.into());
    let picture = Bytes::from(std::fs::read(picture).unwrap());

    let cut = super::cutout_process::Rembg::from_config(&config)
        .unwrap()
        .cut(picture)
        .await
        .unwrap();

    let cut = image::load_from_memory(&cut).unwrap().into_rgba8();
    assert!(cut.pixels().any(|p| p.0[3] < 10));
    assert!(cut.pixels().any(|p| p.0[3] > 245));
}
