use std::path::PathBuf;

use base64::Engine as _;
use serde_json::{json, Value};

use super::images::Rejected;
use super::music::{prepare, MusicJob};
use super::music_clip::{Mode, Task};
use super::music_loop::Pcm;
use super::music_perform::{check, fitted, is_offered, resample_args, Checked, Fit};
use super::music_process::request_for_clip;
use super::music_wav::{self, Audio, Depth};
use crate::config::MediaConfig;

/// Settings with ACE-Step XL and `ffmpeg`, in a folder that holds empty weight files.
struct Setup {
    media: MediaConfig,
    folder: PathBuf,
}

impl Setup {
    fn ace() -> Self {
        let folder = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let mut media = MediaConfig::default();
        let ace = &mut media.music.ace;
        for file in [&ace.lm, &ace.xl] {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        ace.bin_dir = Some(folder.clone());
        ace.model_dir = Some(folder.clone());
        media.ffmpeg_path = Some("ffmpeg".into());
        Self { media, folder }
    }

    fn ask(&self, body: Value) -> Result<Checked, Rejected> {
        check(body.to_string().as_bytes(), &self.media, 42)
    }

    fn job(&self, body: Value) -> MusicJob {
        let decoded = Pcm {
            rate: 48_000,
            channels: 2,
            samples: vec![1; 2 * 96_000],
        };
        self.ask(body).unwrap().into_job(decoded)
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

/// A guide of `seconds` at 44.1 kHz, as base64.
fn guide(seconds: f64, channels: u16) -> String {
    let frames = (seconds * 44_100.0) as usize;
    let audio = Audio {
        rate: 44_100,
        channels,
        samples: vec![0.25; frames * usize::from(channels)],
    };
    base64::engine::general_purpose::STANDARD.encode(music_wav::write(&audio, Depth::Bits16))
}

fn request() -> Value {
    json!({"guide_wav_base64": guide(2.0, 2), "instrument_prompt": "solo cello"})
}

fn with(field: &str, value: Value) -> Value {
    let mut body = request();
    body[field] = value;
    body
}

fn noise_of(job: &MusicJob) -> f64 {
    match job.clips.as_ref().map(|clips| &clips.task) {
        Some(Task::Perform { noise }) => *noise,
        other => panic!("not a performance: {other:?}"),
    }
}

#[test]
fn a_job_remembers_what_the_result_must_match() {
    let job = Setup::ace().job(request());

    let performance = job.perform.expect("a performance");
    assert_eq!(performance.fit.rate, 44_100);
    assert_eq!(performance.fit.channels, 2);
    assert_eq!(performance.fit.frames, 88_200);
    assert!((performance.fit.rms - 0.25).abs() < 0.01);
    assert_eq!(job.seconds, 2.0);
    assert_eq!(job.seed, 42);
    assert_eq!(job.prompt, "solo cello");
}

#[test]
fn strength_runs_from_strict_to_free() {
    let setup = Setup::ace();

    assert!((noise_of(&setup.job(request())) - 0.5).abs() < 1e-9);
    assert!((noise_of(&setup.job(with("strength", json!(1.0)))) - 0.15).abs() < 1e-9);
    assert!((noise_of(&setup.job(with("strength", json!(0.5)))) - 0.325).abs() < 1e-9);
}

#[test]
fn a_short_guide_is_padded_to_ten_seconds() {
    let job = Setup::ace().job(request());

    let source = job.clips.and_then(|clips| clips.source).expect("a source");
    assert_eq!(source.samples.len(), 2 * 480_000);
}

#[test]
fn a_long_guide_gets_a_second_of_silence_after_it() {
    let setup = Setup::ace();
    let decoded = Pcm {
        rate: 48_000,
        channels: 2,
        samples: vec![1; 2 * 20 * 48_000],
    };

    let job = setup.ask(request()).unwrap().into_job(decoded);

    let source = job.clips.and_then(|clips| clips.source).expect("a source");
    assert_eq!(source.samples.len(), 2 * 21 * 48_000);
    assert_eq!(source.samples[source.samples.len() - 1], 0);
}

#[test]
fn the_renderer_is_asked_for_a_cover_that_starts_from_the_guide() {
    let mut body = with("bpm", json!(100));
    body["keyscale"] = json!("A minor");
    let job = Setup::ace().job(body);
    let clips = job.clips.as_ref().unwrap();

    let asked = request_for_clip(&job, &clips.task).unwrap();

    assert_eq!(clips.mode, Mode::Perform);
    assert_eq!(asked["task_type"], "cover");
    assert_eq!(asked["audio_cover_strength"], 1.0);
    assert_eq!(asked["cover_noise_strength"], 0.5);
    assert_eq!(asked["caption"], "solo cello");
    assert_eq!(asked["bpm"], 100.0);
    assert_eq!(asked["keyscale"], "A minor");
}

#[test]
fn bad_requests_are_refused_with_the_reason() {
    let setup = Setup::ace();

    for (field, value, word) in [
        ("strength", json!(1.5), "strength"),
        ("instrument_prompt", json!("  "), "instrument_prompt"),
        ("model", json!("musicgen"), "ace-step-xl"),
        ("guide_wav_base64", json!("!!"), "base64"),
        ("guide_wav_base64", json!("aGVsbG8="), "WAV"),
        ("guide_wav_base64", json!(guide(2.0, 3)), "mono or stereo"),
        ("guide_wav_base64", json!(guide(0.05, 1)), "seconds long"),
        ("keyscale", json!("H major"), "keyscale"),
        ("loop", json!(true), "loop"),
    ] {
        let message = setup.refused(with(field, value));

        assert!(message.contains(word), "{field}: {message}");
    }
}

#[test]
fn it_is_offered_only_with_ace_step_xl_and_ffmpeg() {
    let mut setup = Setup::ace();
    assert!(is_offered(&setup.media));

    setup.media.ffmpeg_path = None;

    assert!(!is_offered(&setup.media));
    assert!(matches!(setup.ask(request()), Err(Rejected::NotConfigured)));
}

#[test]
fn perform_is_not_a_mode_of_the_music_route() {
    let setup = Setup::ace();
    let body = json!({"prompt": "a", "mode": "perform"}).to_string();

    let answer = prepare(body.as_bytes(), &setup.media, 1);

    assert!(matches!(answer, Err(Rejected::Invalid(m)) if m.contains("invalid request")));
}

fn fit(frames: usize, rms: f32) -> Fit {
    Fit {
        rate: 44_100,
        channels: 2,
        frames,
        rms,
    }
}

fn level(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[test]
fn the_result_has_the_guides_length_and_level() {
    let rendered = Audio {
        rate: 44_100,
        channels: 2,
        samples: vec![0.1; 2 * 500],
    };

    let cut = fitted(rendered.clone(), &fit(300, 0.2));
    let filled = fitted(rendered, &fit(600, 0.2));

    assert_eq!(cut.samples.len(), 600);
    assert!((level(&cut.samples) - 0.2).abs() < 1e-4);
    assert_eq!(filled.samples.len(), 1200);
}

#[test]
fn a_louder_level_never_clips() {
    let mut samples = vec![0.01; 200];
    samples[0] = 0.9;
    let rendered = Audio {
        rate: 44_100,
        channels: 2,
        samples,
    };

    let done = fitted(rendered, &fit(100, 0.8));

    assert!(music_wav::peak(&done) <= 0.999);
}

#[test]
fn a_silent_guide_gives_a_silent_result() {
    let rendered = Audio {
        rate: 44_100,
        channels: 2,
        samples: vec![0.1; 200],
    };

    let done = fitted(rendered, &fit(100, 0.0));

    assert_eq!(music_wav::peak(&done), 0.0);
}

#[test]
fn ffmpeg_is_told_the_format_and_only_reads_the_pipe() {
    let args = resample_args(&fit(1, 0.1)).join(" ");

    assert!(args.contains("-protocol_whitelist pipe -f wav -i pipe:0"));
    assert!(args.contains("-ar 44100 -ac 2 pipe:1"));
}
