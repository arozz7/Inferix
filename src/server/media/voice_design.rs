//! Voices made from a description, and lines spoken in them, with Qwen3-TTS: what a request
//! asks for, checked.

use serde::Deserialize;

use super::images::{invalid, Rejected};
use super::speech_voices::{self as library, is_clip_name};
use crate::config::MediaConfig;

/// The name of the model in the model list.
pub(crate) const MODEL: &str = "qwen3-tts";
/// The licence of the model and of its program.
pub(crate) const LICENSE: &str = "Apache-2.0";
/// The languages Qwen3-TTS speaks, as it names them. `Auto` lets it decide.
pub(crate) const LANGUAGES: [&str; 11] = [
    "Auto",
    "Chinese",
    "English",
    "French",
    "German",
    "Italian",
    "Japanese",
    "Korean",
    "Portuguese",
    "Russian",
    "Spanish",
];
/// Longest line, in characters. Speech takes about four times as long to make as to play.
const MAX_INPUT: usize = 800;
/// Longest description of a voice, in characters.
const MAX_DESCRIPTION: usize = 600;

/// What the request is: a new voice, or a line in a saved one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A voice made from `description`; kept as the clip `save_as` if that is set.
    Design {
        description: String,
        save_as: Option<String>,
    },
    /// A line in the saved clip `voice`, and the words that are said in it.
    Clone { voice: String, reference: String },
}

/// A checked request.
#[derive(Debug, Clone)]
pub(crate) struct VoiceJob {
    pub mode: Mode,
    pub text: String,
    pub language: &'static str,
    pub seed: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    input: Option<String>,
    language: Option<String>,
    seed: Option<u32>,
    description: Option<String>,
    save_as: Option<String>,
    voice: Option<String>,
}

/// Which of the two requests is being checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Design,
    Speak,
}

/// Check a request body. `Speak` reads the clip it names from the clip folder.
pub(crate) fn prepare(kind: Kind, body: &[u8], media: &MediaConfig) -> Result<VoiceJob, Rejected> {
    if !media.voice_design.is_configured() || !media.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let request: Request =
        serde_json::from_slice(body).map_err(|e| invalid(format!("invalid request: {e}")))?;
    let text = request.input.as_deref().map(str::trim).unwrap_or_default();
    if text.is_empty() {
        return Err(invalid("`input` is required"));
    }
    if text.chars().count() > MAX_INPUT {
        return Err(invalid(format!(
            "`input` is too long: at most {MAX_INPUT} characters"
        )));
    }
    let language = language(request.language.as_deref())?;
    let mode = match kind {
        Kind::Design => design(&request, media)?,
        Kind::Speak => speak(&request, media)?,
    };
    Ok(VoiceJob {
        mode,
        text: text.to_string(),
        language,
        seed: request.seed,
    })
}

fn language(asked: Option<&str>) -> Result<&'static str, Rejected> {
    let Some(asked) = asked else {
        return Ok(LANGUAGES[0]);
    };
    LANGUAGES
        .into_iter()
        .find(|name| name.eq_ignore_ascii_case(asked.trim()))
        .ok_or_else(|| {
            invalid(format!(
                "`language` must be one of {}",
                LANGUAGES.join(", ")
            ))
        })
}

fn design(request: &Request, media: &MediaConfig) -> Result<Mode, Rejected> {
    if request.voice.is_some() {
        return Err(invalid(
            "`voice` is for speaking; a design takes `description`",
        ));
    }
    let description = request
        .description
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    if description.is_empty() {
        return Err(invalid("`description` is required"));
    }
    if description.chars().count() > MAX_DESCRIPTION {
        return Err(invalid(format!(
            "`description` is too long: at most {MAX_DESCRIPTION} characters"
        )));
    }
    let save_as = match request.save_as.as_deref() {
        None => None,
        Some(name) => Some(new_clip_name(name, media)?),
    };
    Ok(Mode::Design {
        description: description.to_string(),
        save_as,
    })
}

/// `name`, if a clip can be saved under it: the folder is set, the name is plain, and no
/// clip has it yet.
fn new_clip_name(name: &str, media: &MediaConfig) -> Result<String, Rejected> {
    let folder = media
        .speech
        .voices_dir
        .as_deref()
        .ok_or_else(|| invalid("`save_as` needs `voices_dir` to be set up on this server"))?;
    if !is_clip_name(name) {
        return Err(invalid(
            "`save_as` may hold only letters, digits, `-` and `_`",
        ));
    }
    if library::find(folder, name).is_some() {
        return Err(invalid(format!("a voice called `{name}` exists already")));
    }
    Ok(name.to_string())
}

fn speak(request: &Request, media: &MediaConfig) -> Result<Mode, Rejected> {
    if request.description.is_some() || request.save_as.is_some() {
        return Err(invalid(
            "`description` and `save_as` are for designing a voice; speaking takes `voice`",
        ));
    }
    let name = request
        .voice
        .as_deref()
        .ok_or_else(|| invalid("`voice` is required"))?;
    let folder = media
        .speech
        .voices_dir
        .as_deref()
        .ok_or_else(|| invalid("speaking in a saved voice needs `voices_dir` to be set up"))?;
    let clip = library::find(folder, name)
        .ok_or_else(|| invalid(format!("no saved voice called `{name}`")))?;
    let reference = library::raw_transcript(folder, name)
        .ok_or_else(|| invalid(format!("the voice `{name}` has no transcript")))?;
    debug_assert!(clip.wav.is_file());
    Ok(Mode::Clone {
        voice: name.to_string(),
        reference,
    })
}
