//! Translation between Inferix's speech API and the `sherpa-onnx-offline-tts` command line.

use std::path::Path;

use serde::Deserialize;

use super::images::{invalid, Rejected};
use super::speech_args::{for_command_line, Encoding};
use super::speech_text::plain_english;
use crate::config::SpeechConfig;

/// The one speech model.
pub(crate) const MODEL: &str = "kokoro-82m";
/// Longest `input`, in characters. Windows caps a command line at 32,767, and a character
/// can take three bytes of it.
const MAX_INPUT: usize = 4096;
const SPEEDS: std::ops::RangeInclusive<f32> = 0.25..=4.0;
/// All of Kokoro v1.0's voices. A voice's place here is its speaker number in the model.
const VOICES: [&str; 54] = [
    "af_alloy",
    "af_aoede",
    "af_bella",
    "af_heart",
    "af_jessica",
    "af_kore",
    "af_nicole",
    "af_nova",
    "af_river",
    "af_sarah",
    "af_sky",
    "am_adam",
    "am_echo",
    "am_eric",
    "am_fenrir",
    "am_liam",
    "am_michael",
    "am_onyx",
    "am_puck",
    "am_santa",
    "bf_alice",
    "bf_emma",
    "bf_isabella",
    "bf_lily",
    "bm_daniel",
    "bm_fable",
    "bm_george",
    "bm_lewis",
    "ef_dora",
    "em_alex",
    "ff_siwis",
    "hf_alpha",
    "hf_beta",
    "hm_omega",
    "hm_psi",
    "if_sara",
    "im_nicola",
    "jf_alpha",
    "jf_gongitsune",
    "jf_nezumi",
    "jf_tebukuro",
    "jm_kumo",
    "pf_dora",
    "pm_alex",
    "pm_santa",
    "zf_xiaobei",
    "zf_xiaoni",
    "zf_xiaoxiao",
    "zf_xiaoyi",
    "zm_yunjian",
    "zm_yunxi",
    "zm_yunxia",
    "zm_yunyang",
    "em_santa",
];

/// How a voice is pronounced: eSpeak's language code (none for Mandarin, which is read
/// from its lexicon) and the lexicons, in the order they are tried.
struct Language {
    code: &'static str,
    lexicons: &'static [&'static str],
}

/// The language of `voice`, from its first letter. Japanese is left out: the model's
/// lexicon reads kanji as Chinese, so its voices cannot be used.
fn language(voice: &str) -> Option<Language> {
    let (code, lexicons): (&'static str, &'static [&'static str]) = match voice.chars().next()? {
        'a' => ("en-us", &["lexicon-us-en.txt"]),
        // British English is `en`; `en-gb` makes the program fail.
        'b' => ("en", &["lexicon-gb-en.txt"]),
        'e' => ("es", &["lexicon-us-en.txt"]),
        'f' => ("fr", &["lexicon-us-en.txt"]),
        'h' => ("hi", &["lexicon-us-en.txt"]),
        'i' => ("it", &["lexicon-us-en.txt"]),
        'p' => ("pt-br", &["lexicon-us-en.txt"]),
        'z' => ("", &["lexicon-zh.txt", "lexicon-us-en.txt"]),
        _ => return None,
    };
    Some(Language { code, lexicons })
}

/// The voices that can be asked for.
fn offered() -> impl Iterator<Item = &'static str> {
    VOICES.into_iter().filter(|voice| language(voice).is_some())
}

#[derive(Debug, Deserialize)]
struct SpeechRequest {
    input: Option<String>,
    model: Option<String>,
    voice: Option<String>,
    speed: Option<f32>,
    response_format: Option<String>,
}

/// A request that has been checked.
#[derive(Debug)]
pub(crate) struct SpeechJob {
    /// What to say. Plain ASCII for an English voice.
    pub text: String,
    pub voice: &'static str,
    pub speaker: usize,
    pub speed: f32,
    encoding: Encoding,
}

impl SpeechJob {
    /// The program's arguments. `output` is the sound file it is to write.
    pub(crate) fn args(&self, speech: &SpeechConfig, output: &str) -> Vec<String> {
        let folder = speech.model_dir.as_deref().unwrap_or(Path::new("."));
        let file = |name: &str| folder.join(name).display().to_string();
        let language = language(self.voice).expect("only voices with a language are accepted");
        let lexicons: Vec<String> = language.lexicons.iter().map(|name| file(name)).collect();
        let mut args = vec![
            format!("--kokoro-model={}", file("model.onnx")),
            format!("--kokoro-voices={}", file("voices.bin")),
            format!("--kokoro-tokens={}", file("tokens.txt")),
            format!("--kokoro-data-dir={}", file("espeak-ng-data")),
            format!("--kokoro-lexicon={}", lexicons.join(",")),
        ];
        if !language.code.is_empty() {
            args.push(format!("--kokoro-lang={}", language.code));
        }
        args.extend([
            format!("--sid={}", self.speaker),
            // The program takes a length: the longer, the slower.
            format!("--kokoro-length-scale={}", 1.0 / self.speed),
            format!("--num-threads={}", speech.threads),
            format!("--output-filename={output}"),
            // Whatever follows is text, even if it looks like an option.
            "--".to_string(),
            for_command_line(&self.text, self.encoding),
        ]);
        args
    }
}

/// Check a request and translate it.
pub(crate) fn prepare(body: &[u8], speech: &SpeechConfig) -> Result<SpeechJob, Rejected> {
    prepare_with(body, speech, Encoding::current())
}

/// [`prepare`] on a system that passes arguments as `encoding` says.
pub(super) fn prepare_with(
    body: &[u8],
    speech: &SpeechConfig,
    encoding: Encoding,
) -> Result<SpeechJob, Rejected> {
    if !speech.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let request: SpeechRequest =
        serde_json::from_slice(body).map_err(|e| invalid(format!("invalid request: {e}")))?;

    if request.model.as_deref().is_some_and(|model| model != MODEL) {
        return Err(invalid(format!("unknown speech model; available: {MODEL}")));
    }
    if request
        .response_format
        .as_deref()
        .is_some_and(|format| format != "wav")
    {
        return Err(invalid("only `response_format: wav` is supported"));
    }
    let name = request.voice.as_deref().unwrap_or(&speech.default_voice);
    let (speaker, voice) = VOICES
        .iter()
        .enumerate()
        .find(|(_, voice)| **voice == name && language(voice).is_some())
        .ok_or_else(|| {
            invalid(format!(
                "unknown voice; available: {}",
                offered().collect::<Vec<_>>().join(", ")
            ))
        })?;
    let speed = request.speed.unwrap_or(1.0);
    if !SPEEDS.contains(&speed) {
        return Err(invalid("`speed` must be from 0.25 to 4"));
    }

    let too_long = || invalid(format!("`input` must be at most {MAX_INPUT} characters"));
    let input = request.input.unwrap_or_default();
    if input.chars().count() > MAX_INPUT {
        return Err(too_long());
    }
    // American and British voices speak English, which the program receives as ASCII.
    let english = matches!(voice.chars().next(), Some('a' | 'b'));
    let text = if english {
        plain_english(&input)
    } else {
        tidy(&input)
    };
    if !text.chars().any(char::is_alphanumeric) {
        return Err(invalid("`input` is required: it has nothing to say"));
    }
    // Spelling signs out can lengthen it.
    if text.chars().count() > MAX_INPUT {
        return Err(too_long());
    }
    if !encoding.can_carry(&text) {
        return Err(invalid(
            "this server's Windows code page cannot pass letters outside ASCII to the \
             speech program; use an English voice or plain letters",
        ));
    }

    Ok(SpeechJob {
        text,
        voice,
        speaker,
        speed,
        encoding,
    })
}

/// `text` with its control characters taken out and its spaces made single.
fn tidy(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}
