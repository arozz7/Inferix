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
fn an_end_picture_needs_a_start_picture_and_must_be_base64() {
    let job = job(json!({"prompt": "x", "image": "aGk=", "end_image": "aGk="}));
    assert_eq!(job.end_image.as_deref(), Some("aGk="));
    assert!(job_without_end().end_image.is_none());
    assert!(refusal(json!({"prompt": "x", "end_image": "aGk="})).contains("`image`"));
    assert!(
        refusal(json!({"prompt": "x", "image": "aGk=", "end_image": "not base64!"}))
            .contains("end_image")
    );
    assert!(
        refusal(json!({"prompt": "x", "image": "aGk=", "end_image": ""})).contains("end_image")
    );
}

fn job_without_end() -> VideoJob {
    job(json!({"prompt": "x", "image": "aGk="}))
}

#[test]
fn an_end_picture_is_refused_for_a_model_that_takes_none() {
    let mut config = h3();
    config.models[1].video.end_image_input = false;

    let result = prepare(
        br#"{"prompt":"x","image":"aGk=","end_image":"aGk="}"#,
        &config,
        1,
    );

    let Err(Rejected::Invalid(message)) = result else {
        panic!("an end picture must be refused");
    };
    assert!(message.contains("does not take"), "{message}");
}

#[test]
fn a_negative_seed_is_replaced_and_a_chosen_one_is_kept() {
    assert_eq!(job(json!({"prompt": "x", "seed": 42})).seed, 42);
    assert_eq!(job(json!({"prompt": "x", "seed": -1})).seed, 7);
}

/// MiniMax H3: 17k+5 frames, from 22.
fn h3() -> MediaConfig {
    let mut config = media();
    let model = &mut config.models[1];
    model.name = "h3".into();
    model.video.frame_step = 17;
    model.video.frame_offset = 5;
    model.video.min_frames = 22;
    model.video.default_frames = 124;
    model.video.max_frames = 124;
    config
}

fn h3_answer(request: Value) -> Result<VideoJob, Rejected> {
    prepare(request.to_string().as_bytes(), &h3(), 7)
}

#[test]
fn a_model_with_its_own_frame_rule_accepts_its_counts() {
    for frames in [22, 39, 56, 124] {
        let job = h3_answer(json!({"prompt": "x", "frames": frames})).unwrap();
        assert_eq!(job.frames, frames);
    }
    assert_eq!(h3_answer(json!({"prompt": "x"})).unwrap().frames, 124);
}

#[test]
fn a_model_with_its_own_frame_rule_refuses_the_rest_in_its_own_words() {
    for frames in [0, 5, 25, 57, 97] {
        let Err(Rejected::Invalid(message)) = h3_answer(json!({"prompt": "x", "frames": frames}))
        else {
            panic!("{frames} frames must be refused");
        };
        assert!(message.contains("17k+5 (22, 39, 56, ...)"), "{message}");
    }
    let Err(Rejected::Invalid(message)) = h3_answer(json!({"prompt": "x", "frames": 141})) else {
        panic!("141 frames is over the limit");
    };
    assert!(message.contains("at most 124"), "{message}");
}

#[test]
fn a_starting_picture_is_refused_for_a_model_that_takes_none() {
    let mut config = h3();
    config.models[1].video.image_input = false;

    let result = prepare(br#"{"prompt":"x","image":"aGk="}"#, &config, 1);

    let Err(Rejected::Invalid(message)) = result else {
        panic!("a picture must be refused");
    };
    assert!(message.contains("does not take"), "{message}");
}

/// A distilled model that only works on the schedules it was trained for.
fn scheduled() -> MediaConfig {
    let mut config = media();
    let video = &mut config.models[1].video;
    video.steps = 3;
    video.sigmas.insert("2".into(), vec![1.0, 0.4, 0.0]);
    video.sigmas.insert("3".into(), vec![1.0, 0.6, 0.2, 0.0]);
    config
}

fn scheduled_answer(request: Value) -> Result<VideoJob, Rejected> {
    prepare(request.to_string().as_bytes(), &scheduled(), 7)
}

#[test]
fn a_request_can_choose_its_own_steps() {
    assert_eq!(job(json!({"prompt": "x", "steps": 12})).steps, 12);
    assert!(job(json!({"prompt": "x", "steps": 12})).sigmas.is_none());
}

#[test]
fn steps_outside_the_models_range_are_refused() {
    assert!(refusal(json!({"prompt": "x", "steps": 0})).contains("from 1 to 50"));
    assert!(refusal(json!({"prompt": "x", "steps": 51})).contains("from 1 to 50"));
}

#[test]
fn a_model_with_schedules_sends_the_one_for_the_steps() {
    let by_default = scheduled_answer(json!({"prompt": "x"})).unwrap();
    assert_eq!(by_default.steps, 3);
    assert_eq!(by_default.sigmas, Some(vec![1.0, 0.6, 0.2, 0.0]));

    let chosen = scheduled_answer(json!({"prompt": "x", "steps": 2})).unwrap();
    assert_eq!(chosen.sigmas, Some(vec![1.0, 0.4, 0.0]));
}

#[test]
fn a_model_with_schedules_refuses_steps_it_has_none_for() {
    let Err(Rejected::Invalid(message)) = scheduled_answer(json!({"prompt": "x", "steps": 5}))
    else {
        panic!("5 steps must be refused");
    };
    assert!(message.contains("2 or 3"), "{message}");
}

/// H3 Ref2VA: up to two reference pictures, and no starting or end picture.
fn reference_model() -> MediaConfig {
    let mut config = h3();
    let limits = &mut config.models[1].video;
    limits.max_ref_images = 2;
    limits.image_input = false;
    limits.end_image_input = false;
    config
}

fn refused_by(config: &MediaConfig, request: Value) -> String {
    match prepare(request.to_string().as_bytes(), config, 7) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("request must be refused as invalid, got {other:?}"),
    }
}

#[test]
fn reference_pictures_are_kept_in_their_order() {
    let request = json!({"prompt": "x", "ref_images": ["aGk=", "Ynll"]});

    let job = prepare(request.to_string().as_bytes(), &reference_model(), 7).unwrap();

    assert_eq!(job.ref_images, ["aGk=", "Ynll"]);
}

#[test]
fn a_reference_model_also_works_from_the_prompt_alone() {
    for request in [
        json!({"prompt": "x"}),
        json!({"prompt": "x", "ref_images": []}),
    ] {
        let job = prepare(request.to_string().as_bytes(), &reference_model(), 7).unwrap();
        assert!(job.ref_images.is_empty());
    }
}

#[test]
fn reference_pictures_are_refused_for_a_model_that_takes_none() {
    let message = refusal(json!({"prompt": "x", "ref_images": ["aGk="]}));

    assert!(message.contains("does not take `ref_images`"), "{message}");
}

#[test]
fn too_many_or_broken_reference_pictures_are_refused() {
    let config = reference_model();

    let many = refused_by(
        &config,
        json!({"prompt": "x", "ref_images": ["aGk=", "aGk=", "aGk="]}),
    );
    assert!(many.contains("at most 2"), "{many}");

    let broken = refused_by(
        &config,
        json!({"prompt": "x", "ref_images": ["aGk=", "no!"]}),
    );
    assert!(broken.contains("ref_images[1]"), "{broken}");
}

#[test]
fn reference_pictures_cannot_be_mixed_with_a_start_or_end_picture() {
    let mut config = reference_model();
    config.models[1].video.image_input = true;

    let message = refused_by(
        &config,
        json!({"prompt": "x", "image": "aGk=", "ref_images": ["aGk="]}),
    );

    assert!(message.contains("cannot be combined"), "{message}");
}
