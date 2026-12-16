use std::ffi::OsStr;
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use axum::body::Bytes;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use super::cutout::Cutter;
use super::images::Rejected;
use super::mesh::{object, prepare, Generator, MeshJob, MeshOptions, Source};
use super::mesh_process::Maker;
use crate::config::{BackgroundConfig, MediaConfig, MediaModel, MeshConfig, TrellisConfig};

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
            trellis: TrellisConfig {
                cli: Some("trellis-cli".into()),
                model_dir: Some("weights".into()),
                ..TrellisConfig::default()
            },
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

fn fields(fields: &[(&str, &str)]) -> Vec<(String, Bytes)> {
    fields
        .iter()
        .map(|(name, value)| (name.to_string(), Bytes::from(value.to_string())))
        .collect()
}

fn form(alpha: u8, extra: &[(&str, &str)]) -> Vec<(String, Bytes)> {
    let mut parts = vec![("image".to_string(), picture(alpha))];
    parts.extend(fields(extra));
    parts
}

fn asked(parts: Vec<(String, Bytes)>) -> Result<MeshJob, Rejected> {
    prepare(parts, &media(true), 42)
}

#[test]
fn a_bare_request_gets_trellis_and_the_defaults_for_a_game_prop() {
    let job = asked(form(0, &[])).unwrap();
    assert_eq!(job.generator, Generator::Trellis);
    assert_eq!(job.options, MeshOptions::default());
    assert_eq!(job.seed, 42);
}

#[test]
fn triposr_is_the_default_where_trellis_is_not_set_up() {
    let mut media = media(true);
    media.mesh.trellis = TrellisConfig::default();
    let job = prepare(form(0, &[]), &media, 1).unwrap();
    assert_eq!(job.generator, Generator::TripoSr);
}

#[test]
fn a_model_that_is_not_set_up_is_refused() {
    let mut media = media(true);
    media.mesh.python = None;
    let refused = prepare(form(0, &[("model", "triposr")]), &media, 1);
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("trellis2")));
}

#[test]
fn every_triposr_option_can_be_set() {
    let fields = [
        ("model", "triposr"),
        ("triangles", "5000"),
        ("resolution", "384"),
        ("threshold", "12.5"),
        ("texture", "0"),
        ("height", "0.4"),
    ];
    let job = asked(form(0, &fields)).unwrap();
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
        ("texture", "777"),
        ("height", "0"),
        ("height", "tall"),
        ("seed", "-4"),
        ("quality", "high"),
        ("resolution", "256"),
        ("threshold", "25"),
    ] {
        let refused = asked(form(0, &[field]));
        assert!(matches!(refused, Err(Rejected::Invalid(_))), "{field:?}");
    }
}

#[test]
fn a_prompt_becomes_an_image_job_with_the_same_seed() {
    let job = asked(fields(&[("prompt", "a stone well"), ("seed", "7")])).unwrap();
    let Source::Prompt(image) = job.source else {
        panic!("not a prompt job");
    };
    assert!(image.transparent);
    assert_eq!(image.seed, 7);
    assert!(image.body.to_string().contains("a stone well"));
}

#[test]
fn a_request_needs_exactly_one_of_a_picture_and_a_prompt() {
    let neither = asked(Vec::new());
    assert!(matches!(neither, Err(Rejected::Invalid(_))));
    let both = asked(form(0, &[("prompt", "a well")]));
    assert!(matches!(both, Err(Rejected::Invalid(m)) if m.contains("not both")));
}

#[test]
fn a_prompt_and_an_opaque_picture_both_need_background_removal() {
    let bare = media(false);
    let drawn = prepare(fields(&[("prompt", "a well")]), &bare, 1);
    assert!(matches!(drawn, Err(Rejected::Invalid(m)) if m.contains("background removal")));
    let opaque = prepare(form(255, &[]), &bare, 1);
    assert!(matches!(opaque, Err(Rejected::Invalid(m)) if m.contains("transparent")));
}

#[test]
fn without_settings_there_is_no_3d() {
    let refused = prepare(form(0, &[]), &MediaConfig::default(), 1);
    assert!(matches!(refused, Err(Rejected::NotConfigured)));
}

fn trellis_arguments(options: &MeshOptions) -> Vec<String> {
    let maker = Maker::from_config(Generator::Trellis, &media(true).mesh).unwrap();
    let path = Path::new("x");
    let command = maker.command(path, path, path, options, 9);
    let arguments = command.as_std().get_args();
    arguments
        .map(|a: &OsStr| a.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn trellis_is_told_the_triangles_the_texture_size_and_to_stay_on_the_gpu() {
    let line = trellis_arguments(&MeshOptions::default()).join(" ");
    for expected in [
        "--res 512",
        "--require-gpu",
        "--seed 9",
        "--faces 15000",
        "--atlas 1024",
    ] {
        assert!(line.contains(expected), "{expected} not in {line}");
    }
}

#[test]
fn a_model_without_a_texture_is_for_triposr_only() {
    let refused = asked(form(0, &[("texture", "0")]));
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("triposr")));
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

fn checking() -> MediaConfig {
    let mut media = media(true);
    media.similarity.python = Some("python".into());
    media.similarity.model = Some("dino.onnx".into());
    media
}

fn attempts(media: &MediaConfig, extra: &[(&str, &str)]) -> Result<u32, Rejected> {
    prepare(form(0, extra), media, 42).map(|job| job.attempts)
}

#[test]
fn a_model_may_be_made_twice_where_models_are_checked() {
    assert_eq!(attempts(&checking(), &[]).unwrap(), 2);
    assert_eq!(attempts(&media(true), &[]).unwrap(), 1);
}

#[test]
fn a_pinned_seed_is_tried_once_unless_attempts_are_asked_for() {
    assert_eq!(attempts(&checking(), &[("seed", "5")]).unwrap(), 1);
    let both = [("seed", "5"), ("attempts", "3")];
    assert_eq!(attempts(&checking(), &both).unwrap(), 3);
}

#[test]
fn attempts_that_cannot_be_made_are_refused() {
    let triposr = [("model", "triposr"), ("attempts", "2")];
    for (media, fields) in [
        (checking(), &[("attempts", "0")][..]),
        (checking(), &[("attempts", "4")][..]),
        (checking(), &triposr[..]),
        (media(true), &[("attempts", "2")][..]),
    ] {
        let refused = attempts(&media, fields);
        assert!(matches!(refused, Err(Rejected::Invalid(_))), "{fields:?}");
    }
    assert_eq!(attempts(&media(true), &[("attempts", "1")]).unwrap(), 1);
}
