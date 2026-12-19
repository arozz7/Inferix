use std::path::PathBuf;

use super::images::Rejected;
use super::voice_design::{prepare, Kind, Mode};
use super::voice_process::request_file;
use crate::config::{MediaConfig, MediaModel, SpeechConfig, VoiceDesignConfig};

/// A folder of saved voices that is removed when the test ends.
struct Voices(PathBuf);

impl Voices {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Voices {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn media(voices: &Voices) -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        voice_design: VoiceDesignConfig {
            python: Some("python".into()),
            model_dir: Some("weights".into()),
            ..VoiceDesignConfig::default()
        },
        speech: SpeechConfig {
            voices_dir: Some(voices.0.clone()),
            ..SpeechConfig::default()
        },
        ..MediaConfig::default()
    }
}

fn design(body: &str, media: &MediaConfig) -> Result<super::voice_design::VoiceJob, Rejected> {
    prepare(Kind::Design, body.as_bytes(), media)
}

fn speak(body: &str, media: &MediaConfig) -> Result<super::voice_design::VoiceJob, Rejected> {
    prepare(Kind::Speak, body.as_bytes(), media)
}

fn refused(result: Result<super::voice_design::VoiceJob, Rejected>, word: &str) {
    match result {
        Err(Rejected::Invalid(message)) => {
            assert!(message.contains(word), "`{message}` lacks `{word}`")
        }
        other => panic!("expected a refusal with `{word}`, got {other:?}"),
    }
}

#[test]
fn a_design_needs_a_description_and_a_line() {
    let voices = Voices::new();
    let media = media(&voices);
    let job = design(
        r#"{"description": "old sailor", "input": " Hola. ", "language": "spanish"}"#,
        &media,
    )
    .unwrap();

    assert_eq!(job.text, "Hola.");
    assert_eq!(job.language, "Spanish");
    assert!(matches!(job.mode, Mode::Design { save_as: None, .. }));
    refused(design(r#"{"input": "Hi"}"#, &media), "description");
    refused(design(r#"{"description": "x"}"#, &media), "input");
}

#[test]
fn the_language_defaults_to_auto_and_must_be_one_it_speaks() {
    let voices = Voices::new();
    let media = media(&voices);
    let job = design(r#"{"description": "x", "input": "Hi"}"#, &media).unwrap();

    assert_eq!(job.language, "Auto");
    let body = r#"{"description": "x", "input": "Hi", "language": "Klingon"}"#;
    refused(design(body, &media), "language");
}

#[test]
fn a_design_can_be_saved_under_a_new_plain_name() {
    let voices = Voices::new();
    let media = media(&voices);
    let body =
        |name: &str| format!(r#"{{"description": "x", "input": "Hi", "save_as": "{name}"}}"#);

    let job = design(&body("old-sailor_2"), &media).unwrap();
    assert!(matches!(job.mode, Mode::Design { save_as: Some(n), .. } if n == "old-sailor_2"));
    refused(design(&body("../evil"), &media), "letters");
    std::fs::write(voices.0.join("taken.wav"), b"x").unwrap();
    refused(design(&body("taken"), &media), "exists");
}

#[test]
fn saving_needs_the_clip_folder() {
    let voices = Voices::new();
    let mut media = media(&voices);
    media.speech.voices_dir = None;
    let body = r#"{"description": "x", "input": "Hi", "save_as": "a"}"#;

    refused(design(body, &media), "voices_dir");
    assert!(design(r#"{"description": "x", "input": "Hi"}"#, &media).is_ok());
}

#[test]
fn a_line_is_spoken_in_a_saved_voice_with_the_words_it_was_saved_with() {
    let voices = Voices::new();
    let media = media(&voices);
    std::fs::write(voices.0.join("sailor.wav"), b"RIFF").unwrap();
    std::fs::write(voices.0.join("sailor.txt"), "Está lloviendo.\n").unwrap();

    let job = speak(r#"{"voice": "sailor", "input": "Hola", "seed": 3}"#, &media).unwrap();

    assert_eq!(job.seed, Some(3));
    match &job.mode {
        Mode::Clone { voice, reference } => {
            assert_eq!(
                (voice.as_str(), reference.as_str()),
                ("sailor", "Está lloviendo.")
            )
        }
        other => panic!("{other:?}"),
    }
    refused(
        speak(r#"{"voice": "nobody", "input": "Hola"}"#, &media),
        "no saved voice",
    );
    refused(speak(r#"{"input": "Hola"}"#, &media), "voice");
}

#[test]
fn a_saved_voice_without_its_words_cannot_speak() {
    let voices = Voices::new();
    let media = media(&voices);
    std::fs::write(voices.0.join("mute.wav"), b"RIFF").unwrap();

    refused(
        speak(r#"{"voice": "mute", "input": "Hi"}"#, &media),
        "transcript",
    );
}

#[test]
fn the_two_requests_do_not_take_each_others_fields() {
    let voices = Voices::new();
    let media = media(&voices);
    std::fs::write(voices.0.join("a.wav"), b"RIFF").unwrap();
    std::fs::write(voices.0.join("a.txt"), "Hi").unwrap();

    refused(
        design(
            r#"{"description": "x", "voice": "a", "input": "Hi"}"#,
            &media,
        ),
        "voice",
    );
    refused(
        speak(
            r#"{"voice": "a", "description": "x", "input": "Hi"}"#,
            &media,
        ),
        "description",
    );
    refused(
        design(r#"{"description": "x", "input": "Hi", "speed": 2}"#, &media),
        "unknown",
    );
}

#[test]
fn long_text_is_refused() {
    let voices = Voices::new();
    let media = media(&voices);
    let body = format!(r#"{{"description": "x", "input": "{}"}}"#, "a".repeat(801));

    refused(design(&body, &media), "too long");
}

#[test]
fn without_settings_or_an_image_model_there_are_no_voices() {
    let voices = Voices::new();
    let mut no_images = media(&voices);
    no_images.models.clear();
    for media in [MediaConfig::default(), no_images] {
        let refused = design(r#"{"description": "x", "input": "Hi"}"#, &media);
        assert!(matches!(refused, Err(Rejected::NotConfigured)));
    }
}

#[test]
fn the_script_gets_its_request_as_json_that_keeps_accents() {
    let voices = Voices::new();
    let media = media(&voices);
    let job = design(
        r#"{"description": "señora mayor", "input": "¿Qué tal?", "language": "Spanish", "seed": 5}"#,
        &media,
    )
    .unwrap();

    let request = request_file(&job, None);

    assert_eq!(request["mode"], "design");
    assert_eq!(request["description"], "señora mayor");
    assert_eq!(request["text"], "¿Qué tal?");
    assert_eq!(request["language"], "Spanish");
    assert_eq!(request["seed"], 5);
}

#[test]
fn a_cloned_line_names_the_clip_and_its_words() {
    let voices = Voices::new();
    let media = media(&voices);
    std::fs::write(voices.0.join("a.wav"), b"RIFF").unwrap();
    std::fs::write(voices.0.join("a.txt"), "Hello").unwrap();
    let job = speak(r#"{"voice": "a", "input": "Bye"}"#, &media).unwrap();

    let request = request_file(&job, Some(&voices.0.join("a.wav")));

    assert_eq!(request["mode"], "clone");
    assert_eq!(request["ref_text"], "Hello");
    assert!(request["ref_audio"].as_str().unwrap().ends_with("a.wav"));
    assert_eq!(request["seed"], serde_json::Value::Null);
}

#[test]
fn a_designed_voice_is_kept_once_and_only_when_asked() {
    use super::voice_process::keep;
    let voices = Voices::new();
    let media = media(&voices);
    let saved = design(
        r#"{"description": "x", "input": "¿Qué tal?", "save_as": "sailor"}"#,
        &media,
    )
    .unwrap();
    let plain = design(r#"{"description": "x", "input": "Hi"}"#, &media).unwrap();

    keep(&media, &plain, b"RIFFx").unwrap();
    assert!(!voices.0.join("sailor.wav").exists());
    keep(&media, &saved, b"RIFFx").unwrap();

    assert_eq!(
        std::fs::read(voices.0.join("sailor.wav")).unwrap(),
        b"RIFFx"
    );
    assert_eq!(
        std::fs::read_to_string(voices.0.join("sailor.txt")).unwrap(),
        "¿Qué tal?"
    );
    assert!(keep(&media, &saved, b"other").is_err(), "no overwriting");
    assert_eq!(
        std::fs::read(voices.0.join("sailor.wav")).unwrap(),
        b"RIFFx"
    );
}
