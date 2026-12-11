//! Translation between Inferix's speech API and the `sherpa-onnx-offline-tts` command line.

use serde::Deserialize;

use super::images::{invalid, Rejected};
use super::kokoro_voices::{language, offered, VOICES};
use super::speech_args::Encoding;
use super::speech_command;
use super::speech_numbers::spell_numbers;
use super::speech_text::plain_english;
use super::speech_voices::{self as library, Clip};
use crate::config::SpeechConfig;

/// Kokoro: fixed voices in eight languages.
pub(crate) const KOKORO: &str = "kokoro-82m";
/// ZipVoice: a voice cloned from a reference clip, English.
pub(crate) const ZIPVOICE: &str = "zipvoice";
/// Pocket TTS: a voice cloned from a reference clip, English.
pub(crate) const POCKET: &str = "pocket-tts";
/// Longest `input`, in characters. Windows caps a command line at 32,767, and a character
/// can take three bytes of it.
const MAX_INPUT: usize = 4096;
const SPEEDS: std::ops::RangeInclusive<f32> = 0.25..=4.0;

#[derive(Debug, Deserialize)]
struct SpeechRequest {
    input: Option<String>,
    model: Option<String>,
    voice: Option<String>,
    speed: Option<f32>,
    response_format: Option<String>,
}

/// What speaks the text.
#[derive(Debug)]
pub(crate) enum Engine {
    Kokoro { speaker: usize },
    ZipVoice(Clip),
    Pocket(Clip),
}

/// A request that has been checked.
#[derive(Debug)]
pub(crate) struct SpeechJob {
    /// What to say. Plain ASCII except for the non-English Kokoro voices.
    pub text: String,
    /// A Kokoro voice, or the name of a reference clip.
    pub voice: String,
    pub speed: f32,
    pub engine: Engine,
    pub(super) encoding: Encoding,
}

impl SpeechJob {
    /// The program's arguments. `output` is the sound file it is to write.
    pub(crate) fn args(&self, speech: &SpeechConfig, output: &str) -> Vec<String> {
        speech_command::args(self, speech, output)
    }

    /// The name of the model that speaks.
    pub(crate) fn model(&self) -> &'static str {
        match self.engine {
            Engine::Kokoro { .. } => KOKORO,
            Engine::ZipVoice(_) => ZIPVOICE,
            Engine::Pocket(_) => POCKET,
        }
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
    if request
        .response_format
        .as_deref()
        .is_some_and(|format| format != "wav")
    {
        return Err(invalid("only `response_format: wav` is supported"));
    }
    let speed = request.speed.unwrap_or(1.0);
    if !SPEEDS.contains(&speed) {
        return Err(invalid("`speed` must be from 0.25 to 4"));
    }

    let model = choose_model(&request, speech)?;
    let (voice, engine) = choose_voice(model, request.voice.as_deref(), speech)?;
    if model != KOKORO && speed != 1.0 {
        return Err(invalid(format!("`speed` is not supported by {model}")));
    }

    let input = request.input.unwrap_or_default();
    let text = clean_text(&input, &voice, model)?;
    if !encoding.can_carry(&text) {
        return Err(invalid(
            "this server's Windows code page cannot pass letters outside ASCII to the \
             speech program; use an English voice or plain letters",
        ));
    }
    Ok(SpeechJob {
        text,
        voice,
        speed,
        engine,
        encoding,
    })
}

/// The models that are set up, in the order they are listed.
fn ready_models(speech: &SpeechConfig) -> Vec<&'static str> {
    [
        (KOKORO, speech.kokoro_ready()),
        (ZIPVOICE, speech.zipvoice_ready()),
        (POCKET, speech.pocket_ready()),
    ]
    .into_iter()
    .filter_map(|(name, ready)| ready.then_some(name))
    .collect()
}

/// The model asked for, or the one that has the voice asked for.
fn choose_model(request: &SpeechRequest, speech: &SpeechConfig) -> Result<&'static str, Rejected> {
    let ready = ready_models(speech);
    if let Some(name) = request.model.as_deref() {
        return match [KOKORO, ZIPVOICE, POCKET].into_iter().find(|m| *m == name) {
            Some(model) if ready.contains(&model) => Ok(model),
            Some(model) => Err(invalid(format!("{model} is not set up on this server"))),
            None => Err(invalid(format!(
                "unknown speech model; available: {}",
                ready.join(", ")
            ))),
        };
    }
    let Some(voice) = request.voice.as_deref() else {
        return ready
            .contains(&KOKORO)
            .then_some(KOKORO)
            .ok_or_else(|| invalid("`model` and `voice` are required"));
    };
    if ready.contains(&KOKORO) && offered().any(|name| name == voice) {
        return Ok(KOKORO);
    }
    let is_clip = |model: &str| {
        ready.contains(&model)
            && clips_dir(speech).is_some_and(|dir| library::find(dir, voice).is_some())
    };
    // The preferred clone model first, then the other.
    [speech.clone_model.as_str(), ZIPVOICE, POCKET]
        .into_iter()
        .find_map(|name| [ZIPVOICE, POCKET].into_iter().find(|m| *m == name))
        .filter(|model| is_clip(model))
        .or_else(|| [ZIPVOICE, POCKET].into_iter().find(|m| is_clip(m)))
        .ok_or_else(|| unknown_voice(speech, ready.contains(&KOKORO)))
}

fn clips_dir(speech: &SpeechConfig) -> Option<&std::path::Path> {
    speech.voices_dir.as_deref()
}

/// The refusal for a voice that is nowhere.
fn unknown_voice(speech: &SpeechConfig, with_kokoro: bool) -> Rejected {
    let mut voices: Vec<String> = Vec::new();
    if with_kokoro {
        voices.extend(offered().map(str::to_string));
    }
    voices.extend(clips_dir(speech).map(library::names).unwrap_or_default());
    invalid(format!("unknown voice; available: {}", voices.join(", ")))
}

/// The voice and what speaks it.
fn choose_voice(
    model: &'static str,
    requested: Option<&str>,
    speech: &SpeechConfig,
) -> Result<(String, Engine), Rejected> {
    if model == KOKORO {
        let name = requested.unwrap_or(&speech.default_voice);
        let speaker = VOICES
            .iter()
            .position(|voice| *voice == name && language(voice).is_some())
            .ok_or_else(|| unknown_voice(&SpeechConfig::default(), true))?;
        return Ok((name.to_string(), Engine::Kokoro { speaker }));
    }

    let dir = clips_dir(speech).ok_or_else(|| invalid("no voices folder is set up"))?;
    let name = requested.ok_or_else(|| {
        invalid(format!(
            "`voice` is required: the name of a reference clip ({})",
            library::names(dir).join(", ")
        ))
    })?;
    if !library::is_clip_name(name) {
        return Err(invalid(
            "`voice` must be the name of a reference clip: letters, digits, - and _",
        ));
    }
    let clip = library::find(dir, name).ok_or_else(|| {
        invalid(format!(
            "unknown voice; available: {}",
            library::names(dir).join(", ")
        ))
    })?;
    if model == ZIPVOICE {
        if clip.transcript.is_none() {
            return Err(invalid(format!(
                "voice `{name}` has no transcript: {ZIPVOICE} needs {name}.txt beside the clip"
            )));
        }
        return Ok((name.to_string(), Engine::ZipVoice(clip)));
    }
    Ok((name.to_string(), Engine::Pocket(clip)))
}

/// The text to speak: checked, made plain, and spelled out where the model needs it.
fn clean_text(input: &str, voice: &str, model: &str) -> Result<String, Rejected> {
    let too_long = || invalid(format!("`input` must be at most {MAX_INPUT} characters"));
    if input.chars().count() > MAX_INPUT {
        return Err(too_long());
    }
    // American and British Kokoro voices and the cloned ones speak English, which the
    // program receives as ASCII.
    let english = model != KOKORO || matches!(voice.chars().next(), Some('a' | 'b'));
    let mut text = if english {
        plain_english(input)
    } else {
        tidy(input)
    };
    // ZipVoice leaves digits out, and Pocket TTS garbles prices.
    if model != KOKORO {
        text = spell_numbers(&text);
    }
    if !text.chars().any(char::is_alphanumeric) {
        return Err(invalid("`input` is required: it has nothing to say"));
    }
    // Spelling signs and numbers out can lengthen it.
    if text.chars().count() > MAX_INPUT {
        return Err(too_long());
    }
    Ok(text)
}

/// `text` with its control characters taken out and its spaces made single.
fn tidy(text: &str) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}
