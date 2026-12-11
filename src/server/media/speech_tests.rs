use serde_json::{json, Value};

use super::images::Rejected;
use super::speech::{prepare_with, SpeechJob};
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
    assert_eq!(job.speaker, 3);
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
