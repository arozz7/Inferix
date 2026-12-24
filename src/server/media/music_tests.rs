use std::path::PathBuf;

use serde_json::{json, Value};

use super::images::Rejected;
use super::media_process::music_holder;
use super::music::{prepare, Engine, Format, MusicJob};
use super::music_process::{request_for_composer, single_file_with};
use crate::config::{MediaConfig, MediaKind, SfxConfig};

/// Settings with all four models set up, in a folder that holds empty weight files.
struct Setup {
    media: MediaConfig,
    folder: PathBuf,
}

impl Setup {
    fn all() -> Self {
        let folder = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let mut media = MediaConfig::default();
        let ace = &mut media.music.ace;
        for file in [&ace.lm, &ace.lm_small, &ace.xl, &ace.xl_sft, &ace.standard] {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        ace.bin_dir = Some(folder.clone());
        ace.model_dir = Some(folder.clone());
        media.music.musicgen.python = Some("python".into());
        media.music.musicgen.model_dir = Some("musicgen".into());
        media.sfx.python = Some("python".into());
        media.sfx.model_dir = Some("stable".into());
        media.ffmpeg_path = Some("ffmpeg".into());
        Self { media, folder }
    }

    fn ask(&self, body: Value) -> Result<MusicJob, Rejected> {
        prepare(body.to_string().as_bytes(), &self.media, 42)
    }

    fn refused(&self, body: Value) -> String {
        match self.ask(body) {
            Err(Rejected::Invalid(message)) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn with_clip(body: Value, clips: usize) -> Result<MusicJob, Rejected> {
    let clip = || super::music_loop::Pcm {
        rate: 100,
        channels: 2,
        samples: vec![1; 30 * 200],
    };
    let clips = (0..clips).map(|_| clip()).collect();
    super::music::prepare_with_clips(body.to_string().as_bytes(), clips, &Setup::all().media, 42)
}

#[test]
fn only_ace_step_works_from_a_clip() {
    for model in ["musicgen", "stable-audio-open"] {
        let answer = with_clip(json!({"prompt": "a", "model": model, "mode": "extend"}), 1);
        assert!(
            matches!(answer, Err(Rejected::Invalid(m)) if m.contains("cannot work from a clip"))
        );
    }
}

#[test]
fn a_mode_and_a_file_go_together() {
    assert!(with_clip(json!({"prompt": "a", "mode": "extend"}), 0).is_err());
    assert!(with_clip(json!({"prompt": "a"}), 1).is_err());
    assert!(with_clip(json!({"prompt": "a", "strength": 0.5}), 0).is_err());
}

#[test]
fn only_a_merge_can_go_without_a_prompt() {
    assert!(with_clip(json!({"mode": "merge"}), 2).is_ok());
    assert!(with_clip(json!({"mode": "extend"}), 1).is_err());
}

#[test]
fn a_matching_track_can_loop_and_sing_but_an_extension_cannot() {
    let looped = json!({"prompt": "a", "mode": "match", "loop": true});
    assert!(with_clip(looped, 1).unwrap().loops);
    let sung = json!({"prompt": "a", "mode": "match", "lyrics": "la"});
    assert!(with_clip(sung, 1).is_ok());
    assert!(with_clip(json!({"prompt": "a", "mode": "extend", "loop": true}), 1).is_err());
    assert!(with_clip(json!({"prompt": "a", "mode": "extend", "lyrics": "la"}), 1).is_err());
}

#[test]
fn an_instrument_can_be_added_only_where_the_base_model_is() {
    let body = json!({"mode": "add", "instrument": "bass"});
    let refused = with_clip(body.clone(), 1);
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("not available")));

    let setup = Setup::all();
    std::fs::write(setup.folder.join(&setup.media.music.ace.base), b"").unwrap();
    let clip = super::music_loop::Pcm {
        rate: 100,
        channels: 2,
        samples: vec![1; 30 * 200],
    };
    let ask = |body: &Value| {
        let clips = vec![super::music_loop::Pcm {
            samples: clip.samples.clone(),
            ..clip
        }];
        super::music::prepare_with_clips(body.to_string().as_bytes(), clips, &setup.media, 42)
    };
    assert_eq!(ask(&body).unwrap().prompt, "bass part that fits the music");
    let standard = json!({"mode": "add", "instrument": "bass", "model": "ace-step"});
    assert!(ask(&standard).is_err());
}

#[test]
fn an_accompaniment_needs_the_base_model_and_has_a_prompt_of_its_own() {
    let body = json!({"mode": "accompany"});
    let refused = with_clip(body.clone(), 1);
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("not available")));

    let setup = Setup::all();
    std::fs::write(setup.folder.join(&setup.media.music.ace.base), b"").unwrap();
    let ask = |body: &Value| {
        let clips = vec![super::music_loop::Pcm {
            rate: 100,
            channels: 2,
            samples: vec![1; 30 * 200],
        }];
        super::music::prepare_with_clips(body.to_string().as_bytes(), clips, &setup.media, 42)
    };
    assert!(ask(&body).unwrap().prompt.contains("accompaniment"));
    let described = ask(&json!({"mode": "accompany", "prompt": "house drums and pads"}));
    assert_eq!(described.unwrap().prompt, "house drums and pads");
    assert!(ask(&json!({"mode": "accompany", "model": "ace-step"})).is_err());
}

#[test]
fn an_accompaniment_is_asked_of_the_base_model_for_a_complete_mix() {
    use super::music_clip::{Task, DEFAULT_PARTS};
    use super::music_process::request_for_clip;
    let setup = Setup::all();
    std::fs::write(setup.folder.join(&setup.media.music.ace.base), b"").unwrap();
    let job = setup.ask(json!({"prompt": "drums and pads"})).unwrap();
    let request = request_for_clip(
        &job,
        &Task::Accompany {
            parts: DEFAULT_PARTS.to_vec(),
        },
    )
    .unwrap();
    assert_eq!(request["task_type"], "complete");
    assert_eq!(request["track"], "drums | bass | guitar | keyboard");
    assert_eq!(request["caption"], "drums and pads");
    assert_eq!(request["guidance_scale"], 4.0);
    assert_eq!(request["inference_steps"], 50);
}

#[test]
fn the_sft_model_is_its_own_choice_and_the_turbo_one_stays_the_default() {
    use super::music_process::xl_renderer;
    let setup = Setup::all();
    let default = setup.ask(json!({"prompt": "a"})).unwrap();
    assert_eq!(default.engine, Engine::AceXl);
    let sft = setup
        .ask(json!({"prompt": "a", "model": "ace-step-xl-sft"}))
        .unwrap();
    let ace = &setup.media.music.ace;
    assert_eq!(
        xl_renderer(&setup.media.music, &sft, sft.engine),
        ace.xl_sft
    );
    assert_eq!(
        xl_renderer(&setup.media.music, &default, default.engine),
        ace.xl
    );
    std::fs::remove_file(setup.folder.join(&ace.xl_sft)).unwrap();
    assert!(setup
        .refused(json!({"prompt": "a", "model": "ace-step-xl-sft"}))
        .contains("available:"));
}

#[test]
fn a_bit_depth_and_a_peak_can_be_asked_for_of_the_ace_models() {
    use super::music_wav::Depth;
    let setup = Setup::all();
    let plain = setup.ask(json!({"prompt": "a"})).unwrap();
    assert!(!plain.finish.is_needed());
    let job = setup
        .ask(json!({"prompt": "a", "bit_depth": 24, "peak_dbfs": -1.0}))
        .unwrap();
    assert_eq!(
        (job.finish.depth, job.finish.peak_dbfs),
        (Depth::Bits24, Some(-1.0))
    );
}

#[test]
fn a_bit_depth_or_peak_that_cannot_be_made_is_refused() {
    let setup = Setup::all();
    for body in [
        json!({"prompt": "a", "bit_depth": 20}),
        json!({"prompt": "a", "peak_dbfs": 1.0}),
        json!({"prompt": "a", "peak_dbfs": -30.0}),
        json!({"prompt": "a", "bit_depth": 24, "format": "ogg"}),
        json!({"prompt": "a", "bit_depth": 24, "model": "musicgen"}),
    ] {
        assert!(!setup.refused(body.clone()).is_empty(), "{body}");
    }
    // A loop can be 24-bit now: it is cut in floating point.
    assert!(setup
        .ask(json!({"prompt": "a", "bit_depth": 24, "loop": true}))
        .is_ok());
    // The level can still be set where the depth cannot.
    assert!(setup
        .ask(json!({"prompt": "a", "peak_dbfs": -1.0, "model": "musicgen"}))
        .is_ok());
}

#[test]
fn the_parts_of_an_accompaniment_are_joined_the_way_the_renderer_reads_them() {
    use super::music_clip::Task;
    use super::music_process::request_for_clip;
    let setup = Setup::all();
    let job = setup.ask(json!({"prompt": "a"})).unwrap();
    let task = Task::Accompany {
        parts: vec!["strings", "synth"],
    };
    let request = request_for_clip(&job, &task).unwrap();
    assert_eq!(request["track"], "strings | synth");
}

#[test]
fn a_planner_and_a_temperature_go_to_the_composer() {
    use super::music_process::request_for_composer;
    let setup = Setup::all();
    let plain = setup.ask(json!({"prompt": "a"})).unwrap();
    let request = request_for_composer(&plain, &setup.media.music.ace);
    assert_eq!(request["lm_model"], "acestep-5Hz-lm-4B-Q8_0.gguf");
    assert!(request.get("lm_temperature").is_none());
    let job = setup
        .ask(json!({"prompt": "a", "planner": "1.7b", "temperature": 1.2}))
        .unwrap();
    let request = request_for_composer(&job, &setup.media.music.ace);
    assert_eq!(request["lm_model"], "acestep-5Hz-lm-1.7B-Q8_0.gguf");
    assert_eq!(request["lm_temperature"], 1.2);
}

#[test]
fn a_planner_is_for_a_new_track_not_for_a_clip_or_a_model_without_one() {
    let setup = Setup::all();
    assert!(setup
        .ask(json!({"prompt": "a", "model": "ace-step-xl-sft", "temperature": 0.5}))
        .is_ok());
    assert!(!setup
        .refused(json!({"prompt": "a", "model": "musicgen", "temperature": 0.5}))
        .is_empty());
    assert!(setup
        .refused(json!({"prompt": "a", "temperature": 3.0}))
        .contains("temperature"));
    assert!(setup
        .refused(json!({"prompt": "a", "planner": "9b"}))
        .contains("planner"));
}

#[test]
fn nothing_set_up_means_no_music() {
    let answer = prepare(br#"{"prompt":"a"}"#, &MediaConfig::default(), 1);
    assert!(matches!(answer, Err(Rejected::NotConfigured)));
}

#[test]
fn a_bare_prompt_gets_thirty_seconds_of_xl_as_wav() {
    let job = Setup::all().ask(json!({"prompt": "dungeon"})).unwrap();
    assert_eq!(job.engine, Engine::AceXl);
    assert_eq!((job.seconds, job.seed, job.format), (30.0, 42, Format::Wav));
    assert!(job.lyrics.is_none());
}

#[test]
fn every_model_can_be_asked_for_by_name() {
    let setup = Setup::all();
    for name in [
        "ace-step-xl",
        "ace-step-xl-sft",
        "ace-step",
        "stable-audio-open",
        "musicgen",
    ] {
        let job = setup.ask(json!({"prompt": "a", "model": name})).unwrap();
        assert_eq!(job.engine.name(), name);
    }
}

#[test]
fn a_model_is_offered_only_when_its_weights_are_there() {
    let setup = Setup::all();
    std::fs::remove_file(setup.folder.join(&setup.media.music.ace.xl)).unwrap();
    let job = setup.ask(json!({"prompt": "a"})).unwrap();
    assert_eq!(job.engine, Engine::Ace);
    assert!(setup
        .refused(json!({"prompt": "a", "model": "ace-step-xl"}))
        .contains("available: ace-step,"));
}

#[test]
fn each_model_has_its_own_longest_track() {
    let setup = Setup::all();
    for (name, ok, too_long) in [
        ("ace-step-xl", 600.0, 601.0),
        ("ace-step", 600.0, 601.0),
        ("stable-audio-open", 47.0, 48.0),
        ("musicgen", 30.0, 31.0),
    ] {
        let ask = |seconds: f64| json!({"prompt": "a", "model": name, "duration_seconds": seconds});
        assert!(setup.ask(ask(ok)).is_ok(), "{name}");
        assert!(setup.refused(ask(too_long)).contains("duration_seconds"));
    }
}

#[test]
fn ace_step_has_a_shortest_track() {
    let message = Setup::all().refused(json!({"prompt": "a", "duration_seconds": 5}));
    assert!(message.contains("from 10"));
}

#[test]
fn only_ace_step_sings() {
    let setup = Setup::all();
    let words = "[verse] the road goes on";
    let job = setup.ask(json!({"prompt": "a", "lyrics": words})).unwrap();
    assert_eq!(job.lyrics.as_deref(), Some(words));
    for name in ["stable-audio-open", "musicgen"] {
        let message = setup.refused(json!({"prompt": "a", "model": name, "lyrics": words}));
        assert!(message.contains("instrumental"));
    }
}

#[test]
fn a_request_needs_a_prompt_of_reasonable_length() {
    let setup = Setup::all();
    assert!(setup.refused(json!({"prompt": "  "})).contains("required"));
    assert!(setup
        .refused(json!({"prompt": "a".repeat(501)}))
        .contains("500"));
    let long = json!({"prompt": "a", "lyrics": "a".repeat(4097)});
    assert!(setup.refused(long).contains("4096"));
}

#[test]
fn ogg_needs_ffmpeg() {
    let mut setup = Setup::all();
    let ask = json!({"prompt": "a", "format": "ogg"});
    assert_eq!(setup.ask(ask.clone()).unwrap().format, Format::Ogg);
    setup.media.ffmpeg_path = None;
    assert!(setup.refused(ask).contains("ffmpeg"));
}

#[test]
fn a_field_that_does_not_exist_is_not_silently_ignored() {
    let message = Setup::all().refused(json!({"prompt": "a", "tempo": 90}));
    assert!(message.contains("tempo"));
}

#[test]
fn a_track_without_words_is_asked_for_as_instrumental() {
    let setup = Setup::all();
    let job = setup.ask(json!({"prompt": "town", "seed": 7})).unwrap();
    let request = request_for_composer(&job, &setup.media.music.ace);
    assert_eq!(
        request,
        json!({"caption": "town", "lyrics": "[Instrumental]", "duration": 30.0,
               "seed": 7, "lm_model": "acestep-5Hz-lm-4B-Q8_0.gguf"})
    );
}

#[test]
fn a_step_must_leave_exactly_one_file() {
    let setup = Setup::all();
    let folder = setup.folder.join("step");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("request.json"), b"{}").unwrap();
    let find = || single_file_with(&folder, "json", &["request.json"]);
    assert!(find().is_err());
    std::fs::write(folder.join("request0.json"), b"{}").unwrap();
    assert_eq!(find().unwrap(), folder.join("request0.json"));
    std::fs::write(folder.join("request1.json"), b"{}").unwrap();
    assert!(find().is_err());
}

#[test]
fn music_holds_the_gpu_under_a_name_no_loaded_model_has() {
    // The slot keeps a loaded model only for a job with its name, so this is what gets
    // an image or sound model off the card before a music program loads its own.
    let holder = music_holder();
    assert_eq!(holder.kind, MediaKind::Music);
    let sfx = SfxConfig::default();
    for loaded in [
        sfx.model(crate::config::SFX_MODEL),
        sfx.model(crate::config::MOSS_MODEL),
    ] {
        assert_ne!(holder.name, loaded.name);
    }
}

#[test]
fn a_loop_is_cut_from_a_track_twenty_seconds_longer() {
    let setup = Setup::all();
    for name in ["ace-step-xl", "ace-step", "stable-audio-open"] {
        let ask = json!({"prompt": "a", "model": name, "duration_seconds": 20, "loop": true});
        let job = setup.ask(ask).unwrap();
        assert_eq!(
            (job.seconds, job.generated_seconds()),
            (20.0, 40.0),
            "{name}"
        );
    }
    let plain = setup.ask(json!({"prompt": "a"})).unwrap();
    assert_eq!(plain.generated_seconds(), 30.0);
}

#[test]
fn a_loop_has_to_fit_in_what_its_model_can_generate() {
    let setup = Setup::all();
    for (name, longest) in [
        ("ace-step-xl", 580),
        ("ace-step", 580),
        ("stable-audio-open", 27),
    ] {
        let ask = |seconds: i32| json!({"prompt": "a", "model": name, "duration_seconds": seconds, "loop": true});
        assert!(setup.ask(ask(longest)).is_ok(), "{name}");
        let message = setup.refused(ask(longest + 1));
        assert!(
            message.contains(&format!("to {longest} for a loop")),
            "{message}"
        );
        assert!(setup.refused(ask(9)).contains("from 10"));
    }
}

#[test]
fn a_loop_that_names_no_length_fits_its_model() {
    let ask = json!({"prompt": "a", "model": "stable-audio-open", "loop": true});
    assert_eq!(Setup::all().ask(ask).unwrap().seconds, 27.0);
}

#[test]
fn musicgen_makes_no_loops() {
    let ask = json!({"prompt": "a", "model": "musicgen", "loop": true});
    assert!(Setup::all().refused(ask).contains("long enough"));
}

#[test]
fn a_song_is_not_looped() {
    let ask = json!({"prompt": "a", "lyrics": "la la", "loop": true});
    assert!(Setup::all().refused(ask).contains("instrumental"));
}

#[test]
fn the_tempo_time_signature_and_key_go_to_the_composer() {
    let setup = Setup::all();
    let job = setup
        .ask(json!({"prompt": "town", "seed": 7, "bpm": 124, "time_signature": "3/4", "keyscale": "A minor"}))
        .unwrap();
    let request = request_for_composer(&job, &setup.media.music.ace);
    assert_eq!(request["bpm"], 124);
    assert_eq!(request["timesignature"], "3");
    assert_eq!(request["keyscale"], "A minor");
    let plain = setup.ask(json!({"prompt": "town"})).unwrap();
    assert!(request_for_composer(&plain, &setup.media.music.ace)
        .get("bpm")
        .is_none());
}

#[test]
fn a_tempo_needs_a_model_and_a_mode_that_make_a_new_track() {
    let setup = Setup::all();
    for model in ["musicgen", "stable-audio-open"] {
        let message = setup.refused(json!({"prompt": "a", "model": model, "bpm": 120}));
        assert!(message.contains("ace-step"), "{message}");
    }
    let clip = |mode: &str| with_clip(json!({"prompt": "a", "mode": mode, "bpm": 120}), 1);
    for mode in ["extend", "replace", "restyle", "add", "accompany"] {
        assert!(clip(mode).is_err(), "{mode}");
    }
    assert!(setup.ask(json!({"prompt": "a", "bpm": 120})).is_ok());
    assert!(clip("match").is_ok());
    assert!(setup
        .refused(json!({"prompt": "a", "bpm": 1000}))
        .contains("`bpm`"));
}

#[test]
fn a_style_puts_its_words_first_and_gives_its_tempo_unless_one_is_asked_for() {
    let setup = Setup::all();
    let job = setup
        .ask(json!({"prompt": "rainy night", "style": "deep-house"}))
        .unwrap();
    assert!(job.prompt.starts_with("deep house, "), "{}", job.prompt);
    assert!(job.prompt.ends_with(", rainy night"));
    assert_eq!(job.meta.bpm, Some(122));
    assert_eq!(job.style, Some("deep-house"));
    let own = setup
        .ask(json!({"prompt": "a", "style": "deep-house", "bpm": 118}))
        .unwrap();
    assert_eq!(own.meta.bpm, Some(118));
    // A style is enough of a description.
    let alone = setup.ask(json!({"style": "techno"})).unwrap();
    assert!(alone.prompt.starts_with("techno"));
    assert!(setup
        .refused(json!({"prompt": "a", "style": "polka"}))
        .contains("`style`"));
    // A model that cannot be told a tempo still gets the words.
    let sfx = setup
        .ask(json!({"prompt": "a", "style": "techno", "model": "musicgen"}))
        .unwrap();
    assert!(sfx.prompt.starts_with("techno") && sfx.meta.is_empty());
}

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
