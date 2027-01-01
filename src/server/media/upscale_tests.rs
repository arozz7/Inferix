use std::io::Cursor;

use anyhow::Result;
use axum::body::Bytes;
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use super::images::Rejected;
use super::upscale::{enlarge, prepare, Device, Model, Upscaler, WinkyVariant};
use crate::config::{KandinskyConfig, MediaConfig, MediaModel, UpscaleConfig, WinkyConfig};

fn png(picture: DynamicImage) -> Bytes {
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner().into()
}

/// Stands in for the model: it refuses transparency and answers at four times the size.
struct Fake;

impl Upscaler for Fake {
    async fn upscale(&self, data: Bytes, _scale: u32) -> Result<Bytes> {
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

/// Stands in for Kandinsky: it answers at the size asked for.
struct Native;

impl Upscaler for Native {
    async fn upscale(&self, data: Bytes, scale: u32) -> Result<Bytes> {
        let picture = image::load_from_memory(&data)?;
        let big = picture.resize_exact(
            picture.width() * scale,
            picture.height() * scale,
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
async fn a_model_that_answers_at_the_size_asked_for_is_taken_as_it_is() {
    for scale in [2, 4] {
        let out = enlarge(&Native, sprite(), scale).await.unwrap();
        let out = image::load_from_memory(&out).unwrap().into_rgba8();
        assert_eq!(out.dimensions(), (16 * scale, 8 * scale));
        assert_eq!(out.get_pixel(scale, scale).0, [200, 30, 30, 255]);
        assert_eq!(out.get_pixel(15 * scale, scale).0[3], 0);
    }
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
            kandinsky: KandinskyConfig {
                python: Some("python".into()),
                code_dir: Some("code".into()),
                model_dir: Some("weights".into()),
                ..KandinskyConfig::default()
            },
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
fn kandinsky_runs_on_the_gpu_at_the_models_own_creativity() {
    let job = prepare(form(&[("model", "kandinsky-imagesr")]), &media()).unwrap();
    assert_eq!(
        (job.model, job.device, job.scale, job.creativity),
        (Model::Kandinsky, Device::Gpu, 4, 4)
    );
}

#[test]
fn creativity_can_be_chosen_for_kandinsky() {
    let fields = [("model", "kandinsky-imagesr"), ("creativity", "0")];
    assert_eq!(prepare(form(&fields), &media()).unwrap().creativity, 0);
}

#[test]
fn kandinsky_is_the_default_when_it_is_the_only_one_set_up() {
    let mut only = media();
    only.upscale.sd_cli_path = None;
    assert_eq!(prepare(form(&[]), &only).unwrap().model, Model::Kandinsky);
}

#[test]
fn a_model_that_is_not_set_up_is_refused_naming_the_ones_that_are() {
    let mut without = media();
    without.upscale.kandinsky = KandinskyConfig::default();
    let mut no_images = media();
    no_images.models.clear();
    for media in [without, no_images] {
        let refused = prepare(form(&[("model", "kandinsky-imagesr")]), &media);
        assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("send upscaler")));
    }
    let mut only = media();
    only.upscale.sd_cli_path = None;
    let refused = prepare(form(&[("model", "upscaler")]), &only);
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("kandinsky-imagesr")));
}

#[test]
fn asking_for_a_model_when_none_is_set_up_is_not_configured() {
    let fields = form(&[("model", "kandinsky-imagesr")]);
    let refused = prepare(fields, &MediaConfig::default());
    assert!(matches!(refused, Err(Rejected::NotConfigured)));
}

#[test]
fn kandinsky_is_not_run_on_the_processor_and_takes_smaller_pictures() {
    let on_cpu = form(&[("model", "kandinsky-imagesr"), ("device", "cpu")]);
    assert!(matches!(
        prepare(on_cpu, &media()),
        Err(Rejected::Invalid(_))
    ));
    let big = png(RgbaImage::new(1100, 1100).into());
    let parts = vec![
        ("image".into(), big),
        ("model".into(), Bytes::from("kandinsky-imagesr")),
    ];
    let refused = prepare(parts, &media());
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("1024x1024")));
}

#[test]
fn wrong_fields_are_refused() {
    let wrong = [
        [("scale", "3")],
        [("device", "tpu")],
        [("model", "x")],
        [("creativity", "4")],
        [("seed", "1")],
    ];
    for fields in wrong {
        assert!(matches!(
            prepare(form(&fields), &media()),
            Err(Rejected::Invalid(_))
        ));
    }
}

#[test]
fn creativity_outside_zero_to_eight_is_refused() {
    for level in ["9", "-1", "high"] {
        let fields = [("model", "kandinsky-imagesr"), ("creativity", level)];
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

/// `media()` with WinkyUpscaler set up as well.
fn with_winky(mut media: MediaConfig) -> MediaConfig {
    media.upscale.winky = WinkyConfig {
        python: Some("python".into()),
        code_dir: Some("winky".into()),
        ..WinkyConfig::default()
    };
    media
}

#[test]
fn both_winky_models_run_on_the_processor() {
    for (id, model) in [
        ("winky-fast", Model::Winky(WinkyVariant::Fast)),
        ("winky-detailed", Model::Winky(WinkyVariant::Detailed)),
    ] {
        for device in [None, Some("cpu")] {
            let mut fields = vec![("model", id), ("scale", "2")];
            fields.extend(device.map(|d| ("device", d)));
            let job = prepare(form(&fields), &with_winky(media())).unwrap();
            assert_eq!((job.model, job.device, job.scale), (model, Device::Cpu, 2));
        }
    }
}

#[test]
fn winky_is_not_run_on_the_gpu_and_takes_no_creativity() {
    for (name, value, told) in [("device", "gpu", "cpu"), ("creativity", "4", "creativity")] {
        let fields = [("model", "winky-fast"), (name, value)];
        let refused = prepare(form(&fields), &with_winky(media()));
        assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains(told)));
    }
}

#[test]
fn winky_needs_no_image_model() {
    let media = with_winky(MediaConfig::default());
    let job = prepare(form(&[]), &media).unwrap();
    assert_eq!(
        (job.model, job.device),
        (Model::Winky(WinkyVariant::Fast), Device::Cpu)
    );
}

#[test]
fn setting_winky_up_changes_no_default() {
    let all = prepare(form(&[]), &with_winky(media())).unwrap();
    assert_eq!(all.model, Model::Esrgan);

    let mut without_esrgan = with_winky(media());
    without_esrgan.upscale.model = None;
    let job = prepare(form(&[]), &without_esrgan).unwrap();
    assert_eq!(job.model, Model::Kandinsky);
}

#[test]
fn an_unknown_model_is_answered_with_all_the_names() {
    let refused = prepare(form(&[("model", "x")]), &with_winky(media()));
    let Err(Rejected::Invalid(message)) = refused else {
        panic!("refused");
    };
    for name in [
        "upscaler",
        "kandinsky-imagesr",
        "winky-fast",
        "winky-detailed",
    ] {
        assert!(message.contains(name), "{message}");
    }
}

/// `media()` with the Flash weights of Kandinsky set up as well.
fn with_flash() -> MediaConfig {
    let mut media = media();
    media.upscale.kandinsky.flash_model_dir = Some("flash".into());
    media
}

#[test]
fn flash_is_chosen_by_name_and_behaves_like_kandinsky() {
    let fields = [("model", "kandinsky-imagesr-flash"), ("creativity", "2")];
    let job = prepare(form(&fields), &with_flash()).unwrap();
    assert_eq!(
        (job.model, job.device, job.creativity),
        (Model::KandinskyFlash, Device::Gpu, 2)
    );
    let on_cpu = [("model", "kandinsky-imagesr-flash"), ("device", "cpu")];
    let refused = prepare(form(&on_cpu), &with_flash());
    assert!(matches!(refused, Err(Rejected::Invalid(_))));
}

#[test]
fn flash_takes_the_same_pictures_as_kandinsky() {
    let big = png(RgbaImage::new(1100, 1100).into());
    let parts = vec![
        ("image".into(), big),
        ("model".into(), Bytes::from("kandinsky-imagesr-flash")),
    ];
    let refused = prepare(parts, &with_flash());
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("1024x1024")));
}

#[test]
fn flash_is_refused_without_its_weights() {
    let refused = prepare(form(&[("model", "kandinsky-imagesr-flash")]), &media());
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("not set up")));
}

#[test]
fn setting_flash_up_changes_no_default() {
    let mut media = with_flash();
    media.upscale.model = None;
    let job = prepare(form(&[]), &media).unwrap();
    assert_eq!(job.model, Model::Kandinsky);
}
