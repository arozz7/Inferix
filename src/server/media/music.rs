//! Checks a music request and turns it into a job for one of the music models.

use std::ops::RangeInclusive;

use serde::Deserialize;

use super::images::{invalid, Rejected};
use crate::config::MediaConfig;

/// Longest prompt, in characters.
const MAX_PROMPT: usize = 500;
/// Longest lyrics, in characters.
const MAX_LYRICS: usize = 4096;
const DEFAULT_SECONDS: f64 = 30.0;

/// The models that make music, in the order they are offered: the first one that is set
/// up is used when a request names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Engine {
    AceXl,
    Ace,
    StableAudio,
    MusicGen,
}

impl Engine {
    const ALL: [Self; 4] = [Self::AceXl, Self::Ace, Self::StableAudio, Self::MusicGen];

    /// The name clients send as `model`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AceXl => "ace-step-xl",
            Self::Ace => "ace-step",
            Self::StableAudio => crate::config::SFX_MODEL,
            Self::MusicGen => "musicgen",
        }
    }

    /// The license of the model's weights.
    pub(crate) fn license(self) -> &'static str {
        match self {
            Self::AceXl | Self::Ace => "MIT",
            Self::StableAudio => "Stability AI Community License",
            Self::MusicGen => "CC BY-NC 4.0",
        }
    }

    /// Whether a track from this model may go into something that is sold.
    pub(crate) fn commercial_use(self) -> &'static str {
        match self {
            Self::AceXl | Self::Ace => "yes",
            Self::StableAudio => "under a revenue limit",
            Self::MusicGen => "no",
        }
    }

    /// How long a track may be, in seconds.
    pub(crate) fn seconds(self, media: &MediaConfig) -> RangeInclusive<f64> {
        match self {
            Self::AceXl | Self::Ace => 10.0..=600.0,
            Self::StableAudio => 1.0..=media.sfx.max_seconds,
            Self::MusicGen => 1.0..=30.0,
        }
    }

    pub(crate) fn takes_lyrics(self) -> bool {
        matches!(self, Self::AceXl | Self::Ace)
    }

    fn is_ready(self, media: &MediaConfig) -> bool {
        let ace = &media.music.ace;
        match self {
            Self::AceXl => ace.has(&ace.lm) && ace.has(&ace.xl),
            Self::Ace => ace.has(&ace.lm) && ace.has(&ace.standard),
            Self::StableAudio => media.sfx.stable_ready(),
            Self::MusicGen => media.music.musicgen.is_configured(),
        }
    }

    /// The models that are set up.
    pub(crate) fn available(media: &MediaConfig) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|engine| engine.is_ready(media))
            .collect()
    }
}

/// The file a finished track comes as.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Format {
    #[default]
    Wav,
    Ogg,
}

impl Format {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Ogg => "ogg",
        }
    }

    pub(crate) fn content_type(self) -> &'static str {
        match self {
            Self::Wav => "audio/wav",
            Self::Ogg => "audio/ogg",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MusicRequest {
    prompt: Option<String>,
    lyrics: Option<String>,
    duration_seconds: Option<f64>,
    seed: Option<i64>,
    model: Option<String>,
    #[serde(default)]
    format: Format,
}

/// A request that has been checked.
#[derive(Debug, Clone)]
pub(crate) struct MusicJob {
    pub engine: Engine,
    pub prompt: String,
    /// Words to sing. Without any, the track is instrumental.
    pub lyrics: Option<String>,
    pub seconds: f64,
    pub seed: i64,
    pub format: Format,
}

/// Check a request. `random_seed` is used when the client sends none, so that the seed of
/// every track can be reported.
pub(crate) fn prepare(
    body: &[u8],
    media: &MediaConfig,
    random_seed: i64,
) -> Result<MusicJob, Rejected> {
    let available = Engine::available(media);
    let Some(first) = available.first().copied() else {
        return Err(Rejected::NotConfigured);
    };
    let request: MusicRequest =
        serde_json::from_slice(body).map_err(|e| invalid(format!("invalid request: {e}")))?;
    let engine = match request.model.as_deref() {
        None => first,
        Some(name) => available
            .iter()
            .copied()
            .find(|engine| engine.name() == name)
            .ok_or_else(|| {
                let names: Vec<_> = available.iter().map(|engine| engine.name()).collect();
                invalid(format!(
                    "unknown music model; available: {}",
                    names.join(", ")
                ))
            })?,
    };

    let prompt = request.prompt.unwrap_or_default();
    if prompt.trim().is_empty() {
        return Err(invalid("`prompt` is required"));
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err(invalid(format!(
            "`prompt` must be at most {MAX_PROMPT} characters"
        )));
    }
    let lyrics = request.lyrics.filter(|words| !words.trim().is_empty());
    if let Some(words) = &lyrics {
        if !engine.takes_lyrics() {
            return Err(invalid(format!(
                "`{}` makes instrumental music only; `lyrics` needs `ace-step-xl` or `ace-step`",
                engine.name()
            )));
        }
        if words.chars().count() > MAX_LYRICS {
            return Err(invalid(format!(
                "`lyrics` must be at most {MAX_LYRICS} characters"
            )));
        }
    }
    let range = engine.seconds(media);
    let seconds = request
        .duration_seconds
        .unwrap_or_else(|| DEFAULT_SECONDS.min(*range.end()));
    if !range.contains(&seconds) {
        return Err(invalid(format!(
            "`duration_seconds` must be from {} to {} for `{}`",
            range.start(),
            range.end(),
            engine.name()
        )));
    }
    if request.format == Format::Ogg && media.ffmpeg_path.is_none() {
        return Err(invalid(
            "`format: ogg` needs ffmpeg, which is not set up on this server; ask for wav",
        ));
    }

    Ok(MusicJob {
        engine,
        prompt,
        lyrics,
        seconds,
        seed: request
            .seed
            .filter(|seed| *seed >= 0)
            .unwrap_or(random_seed),
        format: request.format,
    })
}
