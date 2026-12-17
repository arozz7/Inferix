use serde_json::{json, Value};

use super::images::Rejected;
use super::speech::{prepare_with, Engine, SpeechJob};
use super::speech_args::Encoding;
use crate::config::SpeechConfig;

fn speech() -> SpeechConfig {
    SpeechConfig {
        program: Some("C:/voice/tts.exe".into()),
        model_dir: Some("C:/voice/kokoro".into()),
        ..SpeechConfig::default()
    }
}

fn job(request: Value) -> SpeechJob {
    prepare_with(
        request.to_string().as_bytes(),
        &speech(),
        Encoding::Windows1252,
    )
    .expect("request must be accepted")
}

fn refusal(request: Value) -> String {
    match prepare_with(
        request.to_string().as_bytes(),
        &speech(),
        Encoding::Windows1252,
    ) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn args(request: Value) -> Vec<String> {
    job(request).args(&speech(), "out.wav")
}

#[test]
fn only_a_program_and_a_model_folder_turn_speech_on() {
    let request = json!({"input": "Hello"}).to_string();

    let result = prepare_with(
        request.as_bytes(),
        &SpeechConfig::default(),
        Encoding::Direct,
    );

    assert_eq!(result.expect_err("not configured"), Rejected::NotConfigured);
}

#[test]
fn a_bare_request_gets_the_default_voice_at_normal_speed() {
    let job = job(json!({"input": "Hello there."}));

    assert_eq!(job.voice, "af_heart");
    assert!(matches!(job.engine, Engine::Kokoro { speaker: 3 }));
    assert_eq!(job.speed, 1.0);
    assert_eq!(job.text, "Hello there.");
}

#[test]
fn an_american_voice_uses_the_american_pronunciations() {
    let args = args(json!({"input": "Hi", "voice": "am_adam"}));

    assert!(args.contains(&"--sid=11".to_string()));
    assert!(args.contains(&"--kokoro-lang=en-us".to_string()));
    assert!(args.iter().any(|a| a.ends_with("lexicon-us-en.txt")));
}

#[test]
fn a_british_voice_uses_the_british_pronunciations() {
    let args = args(json!({"input": "Hi", "voice": "bf_emma"}));

    assert!(args.contains(&"--sid=21".to_string()));
    // `en-gb` makes the program fail; `en` is eSpeak's name for British English.
    assert!(args.contains(&"--kokoro-lang=en".to_string()));
    assert!(args.iter().any(|a| a.ends_with("lexicon-gb-en.txt")));
}

#[test]
fn a_voice_that_is_not_known_or_not_supported_is_refused() {
    // The Japanese voices are left out: the model's lexicon reads kanji as Chinese.
    for voice in ["jf_alpha", "alloy"] {
        let message = refusal(json!({"input": "Hi", "voice": voice}));

        assert!(message.contains("af_heart"), "{message}");
    }
}

#[test]
fn every_other_language_has_its_own_language_code_and_lexicon() {
    let cases = [
        ("ef_dora", 28, "es"),
        ("ff_siwis", 30, "fr"),
        ("hf_alpha", 31, "hi"),
        ("if_sara", 35, "it"),
        ("pf_dora", 42, "pt-br"),
        ("em_santa", 53, "es"),
    ];
    for (voice, speaker, language) in cases {
        let args = args(json!({"input": "Hola", "voice": voice}));

        assert!(args.contains(&format!("--sid={speaker}")), "{voice}");
        assert!(
            args.contains(&format!("--kokoro-lang={language}")),
            "{voice}"
        );
        assert!(
            args.iter().any(|a| a.starts_with("--kokoro-lexicon=")),
            "{voice}"
        );
    }
}

#[test]
fn mandarin_uses_its_lexicon_and_the_english_one_for_foreign_words() {
    let args = args(json!({"input": "Hello", "voice": "zf_xiaobei"}));

    assert!(args.contains(&"--sid=45".to_string()));
    assert!(!args.iter().any(|a| a.starts_with("--kokoro-lang")));
    let lexicon = args
        .iter()
        .find(|a| a.starts_with("--kokoro-lexicon="))
        .unwrap();
    assert!(lexicon.contains("lexicon-zh.txt,") && lexicon.contains("lexicon-us-en.txt"));
}

#[test]
fn other_languages_keep_their_letters_and_english_does_not() {
    let spanish = job(json!({"input": "Est\u{E1} lloviendo, se\u{F1}or.", "voice": "ef_dora"}));
    let english = job(json!({"input": "Est\u{E1} lloviendo, se\u{F1}or."}));

    assert_eq!(spanish.text, "Est\u{E1} lloviendo, se\u{F1}or.");
    assert_eq!(english.text, "Esta lloviendo, senor.");
}

#[test]
fn text_in_another_script_is_spoken_by_its_own_voices() {
    let job = job(json!({"input": "\u{4F60}\u{597D}\u{FF0C}3\u{70B9}", "voice": "zm_yunxi"}));

    assert_eq!(job.text, "\u{4F60}\u{597D}\u{FF0C}3\u{70B9}");
}

#[test]
fn a_system_that_cannot_carry_other_letters_refuses_them_for_other_languages() {
    let body = json!({"input": "se\u{F1}or", "voice": "ef_dora"}).to_string();
    let plain = json!({"input": "senor", "voice": "ef_dora"}).to_string();

    let refused = prepare_with(body.as_bytes(), &speech(), Encoding::AsciiOnly);
    let accepted = prepare_with(plain.as_bytes(), &speech(), Encoding::AsciiOnly);

    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("code page")));
    assert!(accepted.is_ok());
}

#[test]
fn a_faster_speed_gives_a_shorter_length_scale() {
    let args = args(json!({"input": "Hi", "speed": 2.0}));

    assert!(args.contains(&"--kokoro-length-scale=0.5".to_string()));
}

#[test]
fn speed_has_limits() {
    for speed in [0.0, 0.2, 4.1, -1.0] {
        assert!(refusal(json!({"input": "Hi", "speed": speed})).contains("speed"));
    }
}

#[test]
fn the_text_comes_last_and_cannot_be_read_as_an_option() {
    let args = args(json!({"input": "--output-filename=C:/other.wav"}));

    let last_two = &args[args.len() - 2..];
    assert_eq!(last_two, ["--", "--output-filename=C:/other.wav"]);
}

#[test]
fn input_must_be_present_speakable_and_not_too_long() {
    assert!(refusal(json!({})).contains("input"));
    for input in ["", "   ", "...", "\u{1F389}"] {
        assert!(
            refusal(json!({"input": input})).contains("input"),
            "{input:?}"
        );
    }
    assert!(refusal(json!({"input": "a".repeat(4097)})).contains("4096"));
    job(json!({"input": "a".repeat(4096)}));
}

#[test]
fn input_that_grows_when_spelled_out_is_still_held_to_the_limit() {
    let message = refusal(json!({"input": "\u{2192}".repeat(4096)}));

    assert!(message.contains("4096"), "{message}");
}

#[test]
fn only_wav_and_the_one_model_are_offered() {
    job(json!({"input": "Hi", "model": "kokoro-82m", "response_format": "wav"}));

    assert!(refusal(json!({"input": "Hi", "response_format": "mp3"})).contains("wav"));
    assert!(refusal(json!({"input": "Hi", "model": "tts-1"})).contains("kokoro-82m"));
}

/// Settings with cloned voices, whose folder is removed when they are dropped.
struct Cloning(SpeechConfig);

impl std::ops::Deref for Cloning {
    type Target = SpeechConfig;

    fn deref(&self) -> &SpeechConfig {
        &self.0
    }
}

impl Drop for Cloning {
    fn drop(&mut self) {
        if let Some(folder) = &self.0.voices_dir {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// A voices folder with a clip that has a transcript and one that has none.
fn cloning() -> Cloning {
    let folder = std::env::temp_dir().join(format!("inferix-voices-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("old-woman.wav"), b"RIFF").unwrap();
    std::fs::write(
        folder.join("old-woman.txt"),
        "That\u{2019}s all right, I\u{2019}ll see.",
    )
    .unwrap();
    std::fs::write(folder.join("mute.wav"), b"RIFF").unwrap();
    Cloning(SpeechConfig {
        voices_dir: Some(folder),
        zipvoice_dir: Some("C:/voice/zip".into()),
        zipvoice_vocoder: Some("C:/voice/vocos.onnx".into()),
        pocket_dir: Some("C:/voice/pocket".into()),
        ..speech()
    })
}

fn clone_job(request: Value) -> SpeechJob {
    prepare_with(
        request.to_string().as_bytes(),
        &cloning(),
        Encoding::Windows1252,
    )
    .expect("request must be accepted")
}

fn clone_refusal(request: Value) -> String {
    match prepare_with(
        request.to_string().as_bytes(),
        &cloning(),
        Encoding::Windows1252,
    ) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn clone_args(request: Value) -> Vec<String> {
    clone_job(request).args(&cloning(), "out.wav")
}

#[test]
fn zipvoice_gets_the_clip_its_transcript_and_the_text_with_numbers_spelled_out() {
    let args = clone_args(
        json!({"model": "zipvoice", "voice": "old-woman", "input": "Meet me at 3:45 pm."}),
    );

    assert!(args
        .iter()
        .any(|a| a.starts_with("--zipvoice-encoder=") && a.ends_with("encoder.int8.onnx")));
    assert!(args.contains(&"--zipvoice-vocoder=C:/voice/vocos.onnx".to_string()));
    assert!(args
        .iter()
        .any(|a| a.starts_with("--reference-audio=") && a.ends_with("old-woman.wav")));
    assert!(args.contains(&"--reference-text=That's all right, I'll see.".to_string()));
    assert_eq!(
        &args[args.len() - 2..],
        ["--", "Meet me at three forty five pm."]
    );
}

#[test]
fn pocket_tts_needs_only_the_clip_and_gets_numbers_spelled_out_too() {
    let args =
        clone_args(json!({"model": "pocket-tts", "voice": "mute", "input": "Meet me at 3:45 pm."}));

    assert!(args.iter().any(|a| a.starts_with("--pocket-lm-main=")));
    assert!(args
        .iter()
        .any(|a| a.starts_with("--reference-audio=") && a.ends_with("mute.wav")));
    assert!(!args.iter().any(|a| a.starts_with("--reference-text")));
    assert_eq!(
        &args[args.len() - 2..],
        ["--", "Meet me at three forty five pm."]
    );
}

#[test]
fn a_clip_without_model_uses_the_clone_model_and_a_kokoro_voice_stays_with_kokoro() {
    let clone = clone_job(json!({"voice": "old-woman", "input": "Hi"}));
    let kokoro = clone_job(json!({"voice": "af_heart", "input": "Hi"}));

    assert!(matches!(clone.engine, Engine::ZipVoice(_)));
    assert!(matches!(kokoro.engine, Engine::Kokoro { .. }));
}

#[test]
fn zipvoice_cannot_use_a_clip_with_no_transcript() {
    let message = clone_refusal(json!({"model": "zipvoice", "voice": "mute", "input": "Hi"}));

    assert!(
        message.contains("transcript") && message.contains("mute.txt"),
        "{message}"
    );
}

#[test]
fn clones_do_not_change_speed() {
    let message = clone_refusal(
        json!({"model": "zipvoice", "voice": "old-woman", "input": "Hi", "speed": 1.5}),
    );

    assert!(message.contains("speed"), "{message}");
    clone_job(json!({"model": "zipvoice", "voice": "old-woman", "input": "Hi", "speed": 1.0}));
}

#[test]
fn a_clone_model_needs_a_clip_that_exists() {
    let missing = clone_refusal(json!({"model": "zipvoice", "voice": "nobody", "input": "Hi"}));
    let none = clone_refusal(json!({"model": "zipvoice", "input": "Hi"}));

    assert!(
        missing.contains("old-woman") && missing.contains("mute"),
        "{missing}"
    );
    assert!(none.contains("voice"), "{none}");
}

#[test]
fn a_clip_name_cannot_reach_outside_the_voices_folder() {
    for voice in ["../old-woman", "a/b", "..\\x", "old woman", ""] {
        let message = clone_refusal(json!({"model": "zipvoice", "voice": voice, "input": "Hi"}));

        assert!(message.contains("voice"), "{voice:?}: {message}");
    }
}

#[test]
fn a_clone_model_that_is_not_set_up_is_refused_by_name() {
    let settings = cloning();
    let bare = SpeechConfig {
        zipvoice_dir: None,
        ..settings.0.clone()
    };

    let result = prepare_with(
        json!({"model": "zipvoice", "voice": "old-woman", "input": "Hi"})
            .to_string()
            .as_bytes(),
        &bare,
        Encoding::Windows1252,
    );

    assert!(matches!(result, Err(Rejected::Invalid(m)) if m.contains("zipvoice is not set up")));
}

#[test]
fn an_unknown_model_lists_the_ones_that_are_set_up() {
    let message = clone_refusal(json!({"model": "tts-1", "input": "Hi"}));

    assert!(
        message.contains("kokoro-82m, zipvoice, pocket-tts"),
        "{message}"
    );
}

#[test]
fn clone_text_is_made_plain_english_too() {
    let job = clone_job(
        json!({"model": "pocket-tts", "voice": "old-woman", "input": "It\u{2019}s \u{201C}fine\u{201D}"}),
    );

    assert_eq!(job.text, "It's \"fine\"");
}
