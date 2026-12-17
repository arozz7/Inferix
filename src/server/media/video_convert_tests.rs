use std::sync::Mutex;

use anyhow::{bail, Result};
use axum::body::Bytes;
use serde_json::json;

use super::images::Rejected;
use super::video::{prepare, VideoFormat};
use super::video_convert::{in_format, Converter, Ffmpeg};
use crate::config::{MediaConfig, MediaKind, MediaModel};

/// A converter that records what it was given.
struct Fake {
    seen: Mutex<Vec<Bytes>>,
    fail: bool,
}

impl Converter for Fake {
    async fn to_ogv(&self, webm: Bytes) -> Result<Bytes> {
        self.seen.lock().unwrap().push(webm);
        if self.fail {
            bail!("ffmpeg failed");
        }
        Ok(Bytes::from_static(b"OggS-clip"))
    }
}

fn fake(fail: bool) -> Fake {
    Fake {
        seen: Mutex::new(Vec::new()),
        fail,
    }
}

fn media(ffmpeg: bool) -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        ffmpeg_path: ffmpeg.then(|| "ffmpeg".into()),
        models: vec![MediaModel {
            name: "ltx".into(),
            kind: MediaKind::Video,
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    }
}

fn format_of(request: serde_json::Value, ffmpeg: bool) -> Result<VideoFormat, Rejected> {
    prepare(request.to_string().as_bytes(), &media(ffmpeg), 1).map(|job| job.format)
}

#[test]
fn a_clip_is_a_webm_unless_ogv_is_asked_for() {
    assert_eq!(
        format_of(json!({"prompt": "x"}), true),
        Ok(VideoFormat::Webm)
    );
    assert_eq!(
        format_of(json!({"prompt": "x", "output_format": "webm"}), false),
        Ok(VideoFormat::Webm)
    );
    assert_eq!(
        format_of(json!({"prompt": "x", "output_format": "ogv"}), true),
        Ok(VideoFormat::Ogv)
    );
}

#[test]
fn ogv_is_refused_without_ffmpeg_and_other_formats_always() {
    let Err(Rejected::Invalid(message)) =
        format_of(json!({"prompt": "x", "output_format": "ogv"}), false)
    else {
        panic!("ogv must be refused without ffmpeg");
    };
    assert!(
        message.contains("ffmpeg") && !message.contains('/'),
        "{message}"
    );
    assert!(matches!(
        format_of(json!({"prompt": "x", "output_format": "mp4"}), true),
        Err(Rejected::Invalid(_))
    ));
}

#[test]
fn each_format_has_a_name_and_a_content_type() {
    assert_eq!(
        (VideoFormat::Webm.as_str(), VideoFormat::Webm.mime()),
        ("webm", "video/webm")
    );
    assert_eq!(
        (VideoFormat::Ogv.as_str(), VideoFormat::Ogv.mime()),
        ("ogv", "video/ogg")
    );
}

#[tokio::test]
async fn a_webm_is_passed_on_untouched() {
    let converter = fake(false);

    let clip = in_format(
        Some(&converter),
        VideoFormat::Webm,
        Bytes::from_static(b"webm"),
    )
    .await
    .unwrap();

    assert_eq!(&clip[..], b"webm");
    assert!(converter.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_ogv_is_made_from_the_webm() {
    let converter = fake(false);

    let clip = in_format(
        Some(&converter),
        VideoFormat::Ogv,
        Bytes::from_static(b"webm"),
    )
    .await
    .unwrap();

    assert_eq!(&clip[..], b"OggS-clip");
    assert_eq!(&converter.seen.lock().unwrap()[0][..], b"webm");
}

#[tokio::test]
async fn a_failed_conversion_and_a_missing_converter_are_errors() {
    let failing = fake(true);
    let result = in_format(Some(&failing), VideoFormat::Ogv, Bytes::new()).await;
    assert!(result.is_err());

    let none: Option<&Fake> = None;
    assert!(in_format(none, VideoFormat::Ogv, Bytes::new())
        .await
        .is_err());
}

#[test]
fn ffmpeg_reads_stdin_writes_stdout_and_keeps_no_metadata() {
    let media = MediaConfig {
        ffmpeg_path: Some("ffmpeg".into()),
        theora_quality: 99,
        ..MediaConfig::default()
    };
    let args = Ffmpeg::from_config(&media).unwrap().args();
    let has = |a: &str| args.iter().any(|x| x == a);

    assert!(has("pipe:0") && has("pipe:1") && has("libtheora"));
    assert!(has("-map_metadata") && has("+bitexact"));
    // Sound is kept when the clip has some (`?`: a clip without is fine), and neither
    // stream carries ffmpeg's version tag.
    assert!(!has("-an"));
    assert!(has("0:v:0") && has("0:a:0?") && has("libvorbis"));
    assert!(has("-flags:v") && has("-flags:a"));
    // The quality is held to Theora's range.
    let q = args.iter().position(|a| a == "-q:v").unwrap();
    assert_eq!(args[q + 1], "10");
}

#[test]
fn without_a_path_there_is_no_converter() {
    assert!(Ffmpeg::from_config(&MediaConfig::default()).is_none());
}

/// Runs the real `ffmpeg` on a real WebM. Needs `INFERIX_TEST_FFMPEG` (the program) and
/// `INFERIX_TEST_WEBM` (a clip; set `INFERIX_TEST_WEBM_HAS_AUDIO=1` if it has sound), so it
/// is skipped unless asked for:
/// `cargo test real_ffmpeg -- --ignored`.
#[tokio::test]
#[ignore = "needs ffmpeg and a WebM clip"]
async fn real_ffmpeg_makes_a_theora_clip_from_a_webm() {
    let (Ok(program), Ok(webm)) = (
        std::env::var("INFERIX_TEST_FFMPEG"),
        std::env::var("INFERIX_TEST_WEBM"),
    ) else {
        panic!("set INFERIX_TEST_FFMPEG and INFERIX_TEST_WEBM");
    };
    let media = MediaConfig {
        ffmpeg_path: Some(program.into()),
        ..MediaConfig::default()
    };
    let webm = Bytes::from(std::fs::read(webm).unwrap());

    let ogv = Ffmpeg::from_config(&media)
        .unwrap()
        .to_ogv(webm.clone())
        .await
        .unwrap();

    assert!(ogv.starts_with(b"OggS"));
    let contains = |needle: &[u8]| ogv.windows(needle.len()).any(|w| w == needle);
    let has_audio = std::env::var("INFERIX_TEST_WEBM_HAS_AUDIO").is_ok();
    assert!(contains(b"\x80theora"));
    assert_eq!(contains(b"\x01vorbis"), has_audio);
    assert!(
        !contains(b"Lavf6") && !contains(b"Lavc6"),
        "ffmpeg's version tags must be gone"
    );
    std::fs::write(std::env::temp_dir().join("inferix-test.ogv"), &ogv).unwrap();
}

#[test]
fn music_is_encoded_as_vorbis_without_video_or_metadata() {
    let args = super::video_convert::audio_args().join(" ");
    assert!(args.contains("-c:a libvorbis"));
    assert!(args.contains("-map_metadata -1"));
    assert!(!args.contains("theora") && !args.contains("0:v"));
}

/// How `once_more` ends, and how often it tried, for attempts that fail `failures` times.
async fn tried(failures: u32) -> (bool, u32) {
    let calls = std::cell::Cell::new(0);
    let result = super::video_convert::once_more(|| {
        calls.set(calls.get() + 1);
        let fails = calls.get() <= failures;
        async move {
            anyhow::ensure!(!fails, "crashed");
            Ok(())
        }
    })
    .await;
    (result.is_ok(), calls.get())
}

#[tokio::test]
async fn an_encode_that_works_is_not_repeated() {
    assert_eq!(tried(0).await, (true, 1));
}

#[tokio::test]
async fn an_encode_that_crashes_once_is_tried_again() {
    assert_eq!(tried(1).await, (true, 2));
}

#[tokio::test]
async fn an_encode_that_keeps_failing_gives_up_after_two() {
    assert_eq!(tried(5).await, (false, 2));
}
