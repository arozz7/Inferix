use serde_json::{json, Value};

use super::images::Rejected;
use super::video::{prepare, VideoJob};
use crate::config::{MediaConfig, MediaKind, MediaModel};

fn media() -> MediaConfig {
    let model = |name: &str, kind| MediaModel {
        name: name.into(),
        kind,
        ..MediaModel::default()
    };
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![
            model("klein", MediaKind::Image),
            model("ltx", MediaKind::Video),
        ],
        ..MediaConfig::default()
    }
}

fn job(request: Value) -> VideoJob {
    prepare(request.to_string().as_bytes(), &media(), 7).expect("request must be accepted")
}

fn refusal(request: Value) -> String {
    match prepare(request.to_string().as_bytes(), &media(), 7) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("request must be refused as invalid, got {other:?}"),
    }
}

#[test]
fn a_bare_prompt_gets_the_default_size_frames_and_seed() {
    let job = job(json!({"prompt": "a tavern"}));

    assert_eq!(job.model.name, "ltx");
    assert_eq!((job.width, job.height), (960, 544));
    assert_eq!((job.frames, job.fps, job.steps), (97, 24, 8));
    assert_eq!(job.seed, 7);
    assert!(job.image.is_none());
}

#[test]
fn a_video_model_is_not_a_picture_model_and_the_other_way_round() {
    let media = media();

    assert_eq!(media.find(None).unwrap().name, "klein");
    assert_eq!(media.find_video(None).unwrap().name, "ltx");
    assert!(media.find(Some("ltx")).is_none());
    assert!(media.find_video(Some("klein")).is_none());
}

#[test]
fn without_a_video_model_the_request_is_not_configured() {
    let mut config = media();
    config.models.retain(|m| m.kind == MediaKind::Image);

    let result = prepare(br#"{"prompt":"x"}"#, &config, 1);

    assert!(matches!(result, Err(Rejected::NotConfigured)));
}

#[test]
fn an_unknown_model_lists_the_video_models_only() {
    let message = refusal(json!({"prompt": "x", "model": "nope"}));

    assert!(message.contains("ltx"), "{message}");
    assert!(!message.contains("klein"), "{message}");
}

#[test]
fn an_empty_or_huge_prompt_is_refused() {
    assert!(refusal(json!({"prompt": "  "})).contains("prompt"));
    assert!(refusal(json!({"prompt": "a".repeat(9000)})).contains("prompt"));
}

#[test]
fn sides_must_be_multiples_of_32_and_within_the_pixel_limit() {
    assert_eq!(job(json!({"prompt": "x", "size": "640x352"})).width, 640);
    assert!(refusal(json!({"prompt": "x", "size": "950x544"})).contains("multiples of 32"));
    assert!(refusal(json!({"prompt": "x", "size": "big"})).contains("size"));
    assert!(refusal(json!({"prompt": "x", "size": "0x544"})).contains("size"));
    assert!(refusal(json!({"prompt": "x", "size": "1280x736"})).contains("too large"));
}

#[test]
fn frames_must_be_8k_plus_1_and_within_the_limit() {
    assert_eq!(job(json!({"prompt": "x", "frames": 25})).frames, 25);
    assert!(refusal(json!({"prompt": "x", "frames": 24})).contains("8k+1"));
    assert!(refusal(json!({"prompt": "x", "frames": 1})).contains("8k+1"));
    assert!(refusal(json!({"prompt": "x", "frames": 105})).contains("at most 97"));
}

#[test]
fn a_starting_picture_must_be_base64() {
    let job = job(json!({"prompt": "x", "image": "aGk="}));
    assert_eq!(job.image.as_deref(), Some("aGk="));
    assert!(refusal(json!({"prompt": "x", "image": "not base64!"})).contains("image"));
    assert!(refusal(json!({"prompt": "x", "image": ""})).contains("image"));
}

#[test]
fn a_negative_seed_is_replaced_and_a_chosen_one_is_kept() {
    assert_eq!(job(json!({"prompt": "x", "seed": 42})).seed, 42);
    assert_eq!(job(json!({"prompt": "x", "seed": -1})).seed, 7);
}
