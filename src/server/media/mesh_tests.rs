use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use axum::body::Bytes;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use super::cutout::Cutter;
use super::images::Rejected;
use super::mesh::{object, prepare, MeshOptions};
use crate::config::{BackgroundConfig, MediaConfig, MediaModel, MeshConfig};

fn picture(alpha: u8) -> Bytes {
    let picture = DynamicImage::from(RgbaImage::from_pixel(8, 8, Rgba([9, 9, 9, alpha])));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

fn media(background: bool) -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        mesh: MeshConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            model_dir: Some("model".into()),
            ..MeshConfig::default()
        },
        background: BackgroundConfig {
            python: background.then(|| "python".into()),
            model: background.then(|| "model.onnx".into()),
            ..BackgroundConfig::default()
        },
        ..MediaConfig::default()
    }
}

fn form(alpha: u8, fields: &[(&str, &str)]) -> Vec<(String, Bytes)> {
    let mut parts = vec![("image".to_string(), picture(alpha))];
    for (name, value) in fields {
        parts.push((name.to_string(), Bytes::from(value.to_string())));
    }
    parts
}

#[test]
fn a_bare_request_gets_the_defaults_for_a_game_prop() {
    let job = prepare(form(0, &[]), &media(true)).unwrap();
    assert_eq!(job.options, MeshOptions::default());
}

#[test]
fn every_option_can_be_set() {
    let fields = [
        ("triangles", "5000"),
        ("resolution", "384"),
        ("threshold", "12.5"),
        ("texture", "0"),
        ("height", "0.4"),
    ];
    let job = prepare(form(0, &fields), &media(true)).unwrap();
    let expected = MeshOptions {
        triangles: 5000,
        resolution: 384,
        threshold: 12.5,
        texture: 0,
        height: 0.4,
    };
    assert_eq!(job.options, expected);
}

#[test]
fn options_out_of_range_and_unknown_fields_are_refused() {
    for field in [
        ("triangles", "3"),
        ("resolution", "4096"),
        ("threshold", "NaN"),
        ("texture", "777"),
        ("height", "0"),
        ("height", "tall"),
        ("quality", "high"),
    ] {
        let refused = prepare(form(0, &[field]), &media(true));
        assert!(matches!(refused, Err(Rejected::Invalid(_))), "{field:?}");
    }
}

#[test]
fn an_opaque_picture_needs_background_removal() {
    let refused = prepare(form(255, &[]), &media(false));
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("transparent")));
    assert!(!prepare(form(255, &[]), &media(true)).unwrap().cut_out);
}

#[test]
fn without_settings_there_is_no_3d() {
    let refused = prepare(form(0, &[]), &MediaConfig::default());
    assert!(matches!(refused, Err(Rejected::NotConfigured)));
}

#[derive(Default)]
struct Fake(AtomicUsize);

impl Cutter for Fake {
    async fn cut(&self, _picture: Bytes) -> Result<Bytes> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(picture(0))
    }
}

#[tokio::test]
async fn only_a_picture_without_transparency_is_cut_out() {
    let fake = Fake::default();
    object(Some(&fake), picture(0), true).await.unwrap();
    assert_eq!(fake.0.load(Ordering::SeqCst), 0);
    object(Some(&fake), picture(255), false).await.unwrap();
    assert_eq!(fake.0.load(Ordering::SeqCst), 1);
}
