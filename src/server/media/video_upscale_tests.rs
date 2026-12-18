use axum::body::Bytes;

use super::video::VideoFormat;
use super::video_upscale::*;
use crate::config::VideoUpscaleConfig;

/// A folder of weights, removed when the test ends.
struct Weights(std::path::PathBuf);

impl Weights {
    fn with(files: &[&str]) -> Self {
        let folder = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        for file in files {
            std::fs::write(folder.join(file), b"x").unwrap();
        }
        Self(folder)
    }

    fn config(&self) -> VideoUpscaleConfig {
        VideoUpscaleConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            model_dir: Some(self.0.clone()),
            ..VideoUpscaleConfig::default()
        }
    }
}

impl Drop for Weights {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BOTH: [&str; 2] = ["seedvr2_ema_3b-Q4_K_M.gguf", "seedvr2_ema_7b-Q4_K_M.gguf"];

fn clip(width: u32, height: u32, seconds: f64) -> Info {
    Info {
        seconds,
        width,
        height,
    }
}

fn part(name: &str, value: &str) -> (String, Bytes) {
    (name.into(), Bytes::from(value.to_string()))
}

fn plan_with(settings: Vec<(String, Bytes)>, info: Info) -> Result<VideoUpscaleJob, String> {
    let weights = Weights::with(&BOTH);
    let (_, settings) = read_form(
        std::iter::once(part("video", "x"))
            .chain(settings)
            .collect(),
    )?;
    plan(settings, info, &weights.config())
}

#[test]
fn a_clip_is_known_by_its_first_bytes_and_not_by_what_it_is_called() {
    assert_eq!(
        Container::of(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F]),
        Some(Container::Webm)
    );
    assert_eq!(Container::of(b"OggSxxxx"), Some(Container::Ogv));
    assert_eq!(Container::of(b"\0\0\0\x20ftypisom"), Some(Container::Mp4));
    assert_eq!(Container::of(b"#EXTM3U\nhttp://example.com"), None);
    assert_eq!(Container::of(b"RIFF....AVI "), None);
    assert_eq!(Container::of(b""), None);
}

#[test]
fn the_length_and_size_are_read_from_what_ffmpeg_says() {
    let text = "Input #0, mov,mp4, from 'input.mp4':\n  Duration: 00:00:04.17, start: 0.000000, bitrate: 4100 kb/s\n  \
        Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, progressive), \
        864x480 [SAR 1:1 DAR 9:5], 4000 kb/s, 24 fps, 24 tbr\n  Stream #0:1: Audio: aac, 48000 Hz\n";

    assert_eq!(parse_probe(text), Some(clip(864, 480, 4.17)));
    assert_eq!(
        parse_probe(
            "Duration: 01:02:03.50, start: 0\nStream #0:0: Video: vp9, yuv420p, 640x352, 24 fps"
        )
        .map(|info| info.seconds),
        Some(3723.5)
    );
}

#[test]
fn a_clip_with_no_length_or_no_picture_is_not_understood() {
    assert_eq!(
        parse_probe("Duration: N/A, bitrate: N/A\nStream #0:0: Video: vp9, 640x352"),
        None
    );
    assert_eq!(
        parse_probe("Duration: 00:00:04.00, start: 0\nStream #0:0: Audio: aac"),
        None
    );
    assert_eq!(parse_probe(""), None);
}

#[test]
fn a_form_needs_a_clip_and_nothing_it_does_not_know() {
    assert!(read_form(vec![part("resolution", "960")]).is_err());
    assert!(read_form(vec![part("video", "x"), part("prompt", "sharper")]).is_err());
    assert!(read_form(vec![part("video", "x"), part("video", "y")]).is_err());
    assert!(read_form(vec![part("video", "x"), part("resolution", "big")]).is_err());
    assert!(read_form(vec![part("video", "x"), part("format", "avi")]).is_err());
    assert!(read_form(vec![part("video", "x"), part("seed", "-1.5")]).is_err());
    let (clip, _) = read_form(vec![part("video", "x"), part("seed", " 3 ")]).unwrap();
    assert_eq!(clip, Bytes::from("x"));
}

#[test]
fn a_clip_alone_is_doubled_in_size_with_the_first_model_and_a_webm() {
    let job = plan_with(vec![], clip(864, 480, 4.0)).unwrap();

    assert_eq!(job.model, Model::Seed3b);
    assert_eq!(job.resolution, 960);
    assert_eq!(job.format, VideoFormat::Webm);
    assert_eq!(job.seed, 42);
}

#[test]
fn doubling_stops_at_1080_and_at_a_result_that_is_too_wide() {
    assert_eq!(
        plan_with(vec![], clip(1280, 720, 4.0)).unwrap().resolution,
        1080
    );
    // 1280x400 doubled would be 800 high and 2560 wide: the width is the limit.
    assert_eq!(
        plan_with(vec![], clip(1280, 400, 4.0)).unwrap().resolution,
        600
    );
    assert_eq!(
        plan_with(vec![], clip(720, 1280, 4.0)).unwrap().resolution,
        1080
    );
}

#[test]
fn the_settings_are_taken_as_sent() {
    let job = plan_with(
        vec![
            part("resolution", "720"),
            part("model", "seedvr2-7b"),
            part("format", "ogv"),
            part("seed", "9"),
        ],
        clip(640, 352, 2.0),
    )
    .unwrap();

    assert_eq!(
        (job.model, job.resolution, job.format, job.seed),
        (Model::Seed7b, 720, VideoFormat::Ogv, 9)
    );
}

#[test]
fn a_result_has_to_be_larger_than_the_clip_and_within_limits() {
    for resolution in ["480", "100", "1081", "1300"] {
        assert!(
            plan_with(vec![part("resolution", resolution)], clip(864, 480, 4.0)).is_err(),
            "{resolution}"
        );
    }
    assert!(plan_with(vec![part("resolution", "481")], clip(864, 480, 4.0)).is_ok());
    assert!(plan_with(vec![part("seed", "-3")], clip(864, 480, 4.0)).is_err());
}

#[test]
fn clips_that_are_too_long_too_short_or_too_large_are_refused() {
    assert!(plan_with(vec![], clip(864, 480, 15.0)).is_ok());
    assert!(plan_with(vec![], clip(864, 480, 15.5)).is_err());
    assert!(plan_with(vec![], clip(864, 480, 0.2)).is_err());
    assert!(plan_with(vec![], clip(1920, 1080, 4.0)).is_err());
    assert!(plan_with(vec![], clip(1280, 720, 4.0)).is_ok());
    assert!(plan_with(vec![], clip(720, 1280, 4.0)).is_ok());
    assert!(plan_with(vec![], clip(32, 480, 4.0)).is_err());
}

#[test]
fn only_the_models_whose_weights_are_there_are_offered() {
    let both = Weights::with(&BOTH);
    let one = Weights::with(&BOTH[..1]);
    let none = Weights::with(&[]);

    assert_eq!(
        Model::available(&both.config()),
        [Model::Seed3b, Model::Seed7b]
    );
    assert_eq!(Model::available(&one.config()), [Model::Seed3b]);
    assert!(Model::available(&none.config()).is_empty());
    assert!(Model::available(&VideoUpscaleConfig::default()).is_empty());
}

#[test]
fn asking_for_a_model_that_is_not_there_names_the_ones_that_are() {
    let one = Weights::with(&BOTH[..1]);
    let (_, settings) = read_form(vec![part("video", "x"), part("model", "seedvr2-7b")]).unwrap();

    let message = plan(settings, clip(864, 480, 4.0), &one.config()).unwrap_err();

    assert!(message.contains("seedvr2-3b"), "{message}");
    assert!(
        !message.contains("7b\"") && !message.ends_with("seedvr2-7b"),
        "{message}"
    );
}
