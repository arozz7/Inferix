use serde_json::{json, Value};

use super::images::Rejected;
use super::sfx::{prepare, SfxJob};
use crate::config::SfxConfig;

fn sfx() -> SfxConfig {
    SfxConfig {
        python: Some("python".into()),
        model_dir: Some("models/stable-audio-open".into()),
        ..SfxConfig::default()
    }
}

fn job(request: Value) -> SfxJob {
    prepare(request.to_string().as_bytes(), &sfx(), 7).expect("request must be accepted")
}

fn refusal(request: Value) -> String {
    match prepare(request.to_string().as_bytes(), &sfx(), 7) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_python_and_a_model_folder_turn_sound_effects_on() {
    let request = json!({"prompt": "a door"}).to_string();

    let result = prepare(request.as_bytes(), &SfxConfig::default(), 7);

    assert_eq!(result.expect_err("not configured"), Rejected::NotConfigured);
}

#[test]
fn a_bare_prompt_gets_five_seconds_a_hundred_steps_and_the_random_seed() {
    let job = job(json!({"prompt": "footsteps on gravel"}));

    assert_eq!(job.seed, 7);
    assert_eq!(
        job.body,
        json!({
            "prompt": "footsteps on gravel",
            "negative_prompt": "",
            "duration_seconds": 5.0,
            "steps": 100,
            "seed": 7,
        })
    );
}

#[test]
fn what_the_client_sets_is_passed_on() {
    let job = job(json!({
        "prompt": "rain", "negative_prompt": "music", "duration_seconds": 12.5,
        "steps": 40, "seed": 99, "model": "stable-audio-open", "response_format": "wav",
    }));

    assert_eq!(job.seed, 99);
    assert_eq!(job.body["negative_prompt"], "music");
    assert_eq!(job.body["duration_seconds"], 12.5);
    assert_eq!(job.body["steps"], 40);
    assert_eq!(job.body["seed"], 99);
}

#[test]
fn a_negative_seed_means_a_random_one() {
    assert_eq!(job(json!({"prompt": "rain", "seed": -1})).seed, 7);
}

#[test]
fn the_prompt_is_required_and_not_too_long() {
    assert!(refusal(json!({})).contains("prompt"));
    assert!(refusal(json!({"prompt": "   "})).contains("prompt"));
    assert!(refusal(json!({"prompt": "a".repeat(501)})).contains("500"));
    job(json!({"prompt": "a".repeat(500)}));
}

#[test]
fn duration_is_held_to_what_the_model_can_make() {
    for seconds in [0.4, 47.5, -3.0, 0.0] {
        let message = refusal(json!({"prompt": "rain", "duration_seconds": seconds}));
        assert!(message.contains("duration_seconds"), "{message}");
    }
    job(json!({"prompt": "rain", "duration_seconds": 0.5}));
    job(json!({"prompt": "rain", "duration_seconds": 47}));
}

#[test]
fn the_longest_clip_can_be_set_lower() {
    let short = SfxConfig {
        max_seconds: 10.0,
        ..sfx()
    };
    let request = json!({"prompt": "rain", "duration_seconds": 11}).to_string();

    assert!(matches!(
        prepare(request.as_bytes(), &short, 7),
        Err(Rejected::Invalid(m)) if m.contains("10")
    ));
}

#[test]
fn steps_have_limits() {
    for steps in [0, 4, 201] {
        assert!(refusal(json!({"prompt": "rain", "steps": steps})).contains("steps"));
    }
    job(json!({"prompt": "rain", "steps": 5}));
    job(json!({"prompt": "rain", "steps": 200}));
}

#[test]
fn only_wav_and_the_one_model_are_offered() {
    assert!(refusal(json!({"prompt": "rain", "response_format": "mp3"})).contains("wav"));
    assert!(refusal(json!({"prompt": "rain", "model": "other"})).contains("stable-audio-open"));
}

#[test]
fn the_sound_model_is_one_the_gpu_slot_can_load() {
    let model = SfxConfig::default().model();

    assert_eq!(model.name, "stable-audio-open");
    assert_eq!(model.kind, crate::config::MediaKind::Sound);
}
