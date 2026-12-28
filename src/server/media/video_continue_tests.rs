use std::path::Path;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::StatusCode;
use base64::Engine;
use serde_json::{json, Value};

use super::images::Rejected;
use super::video::{prepare, VideoFormat, VideoJob};
use super::video_continue::{audio_args, frame_args, kept_frames, resolve, Source};
use super::video_jobs::{VideoDetails, VideoJobs};
use super::video_upscale::Container;
use super::video_wire::JobState;
use crate::config::{MediaConfig, MediaKind, MediaModel, VideoLimits};

/// The first bytes of a WebM file: enough to be taken for one.
const WEBM: [u8; 8] = [0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4];

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn h3_limits() -> VideoLimits {
    VideoLimits {
        frame_step: 17,
        frame_offset: 5,
        min_frames: 22,
        default_frames: 124,
        max_frames: 124,
        image_input: false,
        end_image_input: false,
        max_ref_images: 4,
        ..VideoLimits::default()
    }
}

fn media() -> MediaConfig {
    let model = |name: &str, video| MediaModel {
        name: name.into(),
        kind: MediaKind::Video,
        video,
        ..MediaModel::default()
    };
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        ffmpeg_path: Some("ffmpeg".into()),
        models: vec![
            model("ref", h3_limits()),
            model("plain", VideoLimits::default()),
        ],
        ..MediaConfig::default()
    }
}

fn job(request: Value) -> VideoJob {
    prepare(request.to_string().as_bytes(), &media(), 7).expect("request must be accepted")
}

fn refused(media: &MediaConfig, request: Value) -> String {
    match prepare(request.to_string().as_bytes(), media, 7) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("request must be refused as invalid, got {other:?}"),
    }
}

#[test]
fn a_finished_job_or_an_uploaded_clip_can_be_continued() {
    let by_job = job(json!({"prompt": "x", "continue_job": "vid_1"}));
    let by_upload =
        job(json!({"prompt": "x", "continue_video": b64(&WEBM), "continue_frames": 39}));

    let by_job = by_job.continuation.expect("a continuation");
    assert_eq!(by_job.frames, 56);
    assert!(matches!(by_job.source, Source::Job(id) if id == "vid_1"));
    let by_upload = by_upload.continuation.expect("a continuation");
    assert_eq!(by_upload.frames, 39);
    assert!(matches!(by_upload.source, Source::Upload(bytes) if bytes == WEBM.as_slice()));
    assert!(job(json!({"prompt": "x"})).continuation.is_none());
}

#[test]
fn a_continuation_can_have_reference_pictures_too() {
    let job = job(json!({"prompt": "x", "continue_job": "vid_1", "ref_images": ["aGk="]}));

    assert_eq!(job.ref_images.len(), 1);
    assert!(job.continuation.is_some());
}

#[test]
fn bad_continuation_requests_are_refused_in_words_the_client_can_use() {
    let media = media();
    let cases = [
        (
            json!({"prompt": "x", "continue_job": "a", "continue_video": b64(&WEBM)}),
            "not both",
        ),
        (
            json!({"prompt": "x", "continue_frames": 56}),
            "`continue_frames` needs",
        ),
        (
            json!({"prompt": "x", "model": "plain", "continue_job": "a"}),
            "cannot continue",
        ),
        (
            json!({"prompt": "x", "continue_job": "a", "continue_frames": 50}),
            "17k+5",
        ),
        (json!({"prompt": "x", "continue_job": ""}), "`continue_job`"),
        (
            json!({"prompt": "x", "continue_video": "not base64!"}),
            "`continue_video`",
        ),
        (
            json!({"prompt": "x", "continue_video": b64(b"#EXTM3U\n")}),
            "`continue_video`",
        ),
    ];

    for (request, expected) in cases {
        let message = refused(&media, request.clone());
        assert!(message.contains(expected), "{request}: {message}");
    }
}

#[test]
fn continuing_needs_ffmpeg() {
    let mut media = media();
    media.ffmpeg_path = None;

    let message = refused(&media, json!({"prompt": "x", "continue_job": "a"}));

    assert!(message.contains("ffmpeg_path"), "{message}");
}

#[test]
fn the_kept_tail_fits_the_models_frame_rule() {
    let limits = h3_limits();

    assert_eq!(kept_frames(124, 56, &limits), Some(56));
    assert_eq!(kept_frames(50, 56, &limits), Some(39));
    assert_eq!(kept_frames(22, 56, &limits), Some(22));
    assert_eq!(kept_frames(21, 56, &limits), None);
}

#[test]
fn ffmpeg_reads_only_the_file_and_only_as_what_it_is() {
    let args = frame_args(
        Container::Webm,
        Path::new("in.bin"),
        Path::new("%05d.png"),
        (864, 480),
        24,
    );
    let line = args.join(" ");

    assert!(
        line.contains("-protocol_whitelist file -f matroska -i in.bin"),
        "{line}"
    );
    assert!(line.contains("fps=24,scale=864:480:force_original_aspect_ratio=increase,crop=864:480"));
    let audio = audio_args(
        Container::Mp4,
        Path::new("in.bin"),
        Path::new("a.wav"),
        2.5,
        1.5,
    )
    .join(" ");
    assert!(
        audio.contains("-protocol_whitelist file -f mov -i in.bin -ss 2.500 -t 1.500"),
        "{audio}"
    );
}

#[test]
fn a_job_to_continue_must_exist_be_finished_and_still_hold_its_clip() {
    let jobs = VideoJobs::new("vid", Duration::from_secs(60)).holding(1);
    let details = VideoDetails {
        model: "ref".into(),
        seed: 1,
        width: 864,
        height: 480,
        frames: 56,
        fps: 24,
        format: VideoFormat::Webm,
    };
    let (first, _) = jobs.create(details.clone(), 1).unwrap();
    let status = |source: &mut Source| resolve(source, &jobs).map_err(|(status, _)| status);

    let mut unknown = Source::Job("vid_nope".into());
    assert_eq!(status(&mut unknown), Err(StatusCode::NOT_FOUND));
    let mut waiting = Source::Job(first.clone());
    assert_eq!(status(&mut waiting), Err(StatusCode::CONFLICT));

    jobs.finish(
        &first,
        JobState::Completed,
        Some(Bytes::from_static(&WEBM)),
        None,
    );
    let mut done = Source::Job(first.clone());
    assert_eq!(status(&mut done), Ok(()));
    assert!(matches!(done, Source::Upload(clip) if clip == WEBM.as_slice()));

    let (second, _) = jobs.create(details, 2).unwrap();
    jobs.finish(
        &second,
        JobState::Completed,
        Some(Bytes::from_static(&WEBM)),
        None,
    );
    let mut dropped = Source::Job(first);
    assert_eq!(status(&mut dropped), Err(StatusCode::GONE));
}
