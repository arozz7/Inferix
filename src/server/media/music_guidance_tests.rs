//! Tests of `guidance`: which jobs take it, what they get without it, and its limits.

use serde_json::{json, Value};

use super::images::Rejected;
use super::music::MusicJob;
use super::music_tests::Setup;

/// A clip job on `setup`, which has the base model, for the tests of the guidance.
fn clip_job(setup: &Setup, body: Value) -> Result<MusicJob, Rejected> {
    std::fs::write(setup.folder.join(&setup.media.music.ace.base), b"").unwrap();
    let clips = vec![super::music_loop::Pcm {
        rate: 100,
        channels: 2,
        samples: vec![1; 30 * 200],
    }];
    super::music::prepare_with_clips(body.to_string().as_bytes(), clips, &setup.media, 42)
}

#[test]
fn guidance_is_four_unless_the_settings_or_the_request_say_otherwise() {
    use super::music_clip::{Task, DEFAULT_PARTS};
    use super::music_process::request_for_clip;
    let mut setup = Setup::all();
    let accompany = || Task::Accompany {
        parts: DEFAULT_PARTS.to_vec(),
    };
    let job = clip_job(&setup, json!({"mode": "accompany"})).unwrap();
    assert_eq!(
        request_for_clip(&job, &accompany()).unwrap()["guidance_scale"],
        4.0
    );
    let job = clip_job(&setup, json!({"mode": "accompany", "guidance": 6.5})).unwrap();
    assert_eq!(
        request_for_clip(&job, &accompany()).unwrap()["guidance_scale"],
        6.5
    );
    let layer = Task::Layer { instrument: "bass" };
    let job = clip_job(
        &setup,
        json!({"mode": "add", "instrument": "bass", "guidance": 7}),
    )
    .unwrap();
    assert_eq!(
        request_for_clip(&job, &layer).unwrap()["guidance_scale"],
        7.0
    );
    setup.media.music.ace.guidance = 5.0;
    let job = clip_job(&setup, json!({"mode": "accompany"})).unwrap();
    assert_eq!(
        request_for_clip(&job, &accompany()).unwrap()["guidance_scale"],
        5.0
    );
    assert_eq!(job.guidance, Some(5.0));
}

#[test]
fn guidance_goes_to_a_new_sft_track_and_to_nothing_else() {
    let setup = Setup::all();
    let job = setup
        .ask(json!({"prompt": "a", "model": "ace-step-xl-sft", "guidance": 6}))
        .unwrap();
    assert_eq!(job.guidance, Some(6.0));
    assert_eq!(
        setup
            .ask(json!({"prompt": "a", "model": "ace-step-xl-sft"}))
            .unwrap()
            .guidance,
        Some(4.0)
    );
    // The turbo models and the other makers take none, so no value is kept or echoed.
    assert_eq!(setup.ask(json!({"prompt": "a"})).unwrap().guidance, None);
    for model in ["ace-step-xl", "ace-step", "musicgen", "stable-audio-open"] {
        let message = setup.refused(json!({"prompt": "a", "model": model, "guidance": 5}));
        assert!(
            message.contains("`guidance`") && message.contains("sft"),
            "{model}: {message}"
        );
    }
    let message = clip_job(
        &setup,
        json!({"prompt": "a", "mode": "extend", "guidance": 5}),
    );
    assert!(matches!(message, Err(Rejected::Invalid(m)) if m.contains("`guidance`")));
}

#[test]
fn guidance_must_be_from_one_to_ten() {
    let setup = Setup::all();
    for value in [0.5, 10.5, -3.0] {
        let message =
            setup.refused(json!({"prompt": "a", "model": "ace-step-xl-sft", "guidance": value}));
        assert!(
            message.contains("`guidance` must be from 1 to 10"),
            "{message}"
        );
    }
    for value in [1.0, 10.0] {
        let ask = json!({"prompt": "a", "model": "ace-step-xl-sft", "guidance": value});
        assert!(setup.ask(ask).is_ok());
    }
}
