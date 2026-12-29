//! Checks a music request and turns it into a job for one of the music models.

use std::ops::RangeInclusive;

use serde::Deserialize;

use super::images::{invalid, Rejected};
use super::music_clip::{self, ClipOptions, ClipWork, Mode};
use super::music_loop::Pcm;
use super::music_loop::EXTRA_SECONDS;
use super::music_meta::Meta;
use super::music_perform::Performance;
use super::music_planner::Planner;
use super::music_styles;
use super::music_wav::{Depth, Finish};
use crate::config::{AceConfig, MediaConfig};

/// Longest prompt, in characters.
const MAX_PROMPT: usize = 500;
/// Longest lyrics, in characters.
const MAX_LYRICS: usize = 4096;
const DEFAULT_SECONDS: f64 = 30.0;
/// The shortest loop, in seconds. Much less and the blend would be most of it.
const MIN_LOOP_SECONDS: f64 = 10.0;

/// The models that make music, in the order they are offered: the first one that is set
/// up is used when a request names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Engine {
    AceXl,
    /// The XL model trained on curated data: a brighter sound than the turbo one.
    AceXlSft,
    Ace,
    StableAudio,
    MusicGen,
}

impl Engine {
    const ALL: [Self; 5] = [
        Self::AceXl,
        Self::Ace,
        Self::AceXlSft,
        Self::StableAudio,
        Self::MusicGen,
    ];

    /// The name clients send as `model`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AceXl => "ace-step-xl",
            Self::AceXlSft => "ace-step-xl-sft",
            Self::Ace => "ace-step",
            Self::StableAudio => crate::config::SFX_MODEL,
            Self::MusicGen => "musicgen",
        }
    }

    /// The license of the model's weights.
    pub(crate) fn license(self) -> &'static str {
        match self {
            Self::AceXl | Self::AceXlSft | Self::Ace => "MIT",
            Self::StableAudio => "Stability AI Community License",
            Self::MusicGen => "CC BY-NC 4.0",
        }
    }

    /// Whether a track from this model may go into something that is sold.
    pub(crate) fn commercial_use(self) -> &'static str {
        match self {
            Self::AceXl | Self::AceXlSft | Self::Ace => "yes",
            Self::StableAudio => "under a revenue limit",
            Self::MusicGen => "no",
        }
    }

    /// How long a track may be, in seconds.
    pub(crate) fn seconds(self, media: &MediaConfig) -> RangeInclusive<f64> {
        match self {
            Self::AceXl | Self::AceXlSft | Self::Ace => 10.0..=600.0,
            Self::StableAudio => 1.0..=media.sfx.max_seconds,
            Self::MusicGen => 1.0..=30.0,
        }
    }

    /// How long a loop may be, in seconds, if the model can make one. A loop is cut from a
    /// longer track, which has to fit in what the model can generate.
    pub(crate) fn loop_seconds(self, media: &MediaConfig) -> Option<RangeInclusive<f64>> {
        let longest = self.seconds(media).end() - EXTRA_SECONDS;
        (longest > MIN_LOOP_SECONDS).then_some(MIN_LOOP_SECONDS..=longest)
    }

    /// The ways the model can work from clips a client sends.
    pub(crate) fn modes(self, media: &MediaConfig) -> Vec<Mode> {
        let ace = &media.music.ace;
        // Adding an instrument or an accompaniment takes the base model, which there is only an
        // XL of.
        let needs_base = |mode: &Mode| matches!(mode, Mode::Add | Mode::Accompany);
        let offered = |mode: &Mode| match self {
            Self::AceXl | Self::AceXlSft => !needs_base(mode) || ace.has(&ace.base),
            Self::Ace => !needs_base(mode),
            Self::StableAudio | Self::MusicGen => false,
        };
        Mode::ALL.into_iter().filter(offered).collect()
    }

    pub(crate) fn takes_lyrics(self) -> bool {
        matches!(self, Self::AceXl | Self::AceXlSft | Self::Ace)
    }

    fn is_ready(self, media: &MediaConfig) -> bool {
        let ace = &media.music.ace;
        match self {
            Self::AceXl => ace.has(&ace.lm) && ace.has(&ace.xl),
            Self::AceXlSft => ace.has(&ace.lm) && ace.has(&ace.xl_sft),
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
    #[serde(default, rename = "loop")]
    loops: bool,
    mode: Option<Mode>,
    bpm: Option<f64>,
    time_signature: Option<String>,
    keyscale: Option<String>,
    style: Option<String>,
    planner: Option<String>,
    temperature: Option<f64>,
    guidance: Option<f64>,
    bit_depth: Option<u64>,
    peak_dbfs: Option<f64>,
    start: Option<f64>,
    end: Option<f64>,
    strength: Option<f64>,
    instrument: Option<String>,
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
    /// Deliver a seamless loop of `seconds`.
    pub loops: bool,
    /// The clips to work from, if the client sent any.
    pub clips: Option<ClipWork>,
    /// The tempo, time signature and key the client fixed (or the style's tempo).
    pub meta: Meta,
    /// Which planner composes the track and how freely.
    pub planner: Planner,
    /// How closely the renderer follows the description, for the models that take it: the
    /// request's, or the settings'. `None` for the turbo models and the other makers.
    pub guidance: Option<f64>,
    /// The style the client named.
    pub style: Option<&'static str>,
    /// The bit depth and peak level of the file that is delivered.
    pub finish: Finish,
    /// Set when the track is a guide played again, and so must be fitted to it.
    pub perform: Option<Performance>,
}

impl MusicJob {
    /// How many seconds the model is asked for.
    pub(crate) fn generated_seconds(&self) -> f64 {
        if self.loops {
            self.seconds + EXTRA_SECONDS
        } else {
            self.seconds
        }
    }
}

/// What a merge is described as when the client does not describe it.
const MERGE_PROMPT: &str = "smooth musical transition from one piece of music into another";
/// What an accompaniment is described as when the client does not describe it.
const ACCOMPANY_PROMPT: &str = "full band accompaniment that fits the music";

/// Check a request that came without audio files. `random_seed` is used when the client
/// sends none, so that the seed of every track can be reported.
pub(crate) fn prepare(
    body: &[u8],
    media: &MediaConfig,
    random_seed: i64,
) -> Result<MusicJob, Rejected> {
    prepare_with_clips(body, Vec::new(), media, random_seed)
}

/// Check a request and the audio files that came with it, already decoded.
pub(crate) fn prepare_with_clips(
    body: &[u8],
    clips: Vec<Pcm>,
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

    let finish = finish_of(&request, engine)?;

    let plan = match request.mode {
        Some(mode) => {
            let modes = engine.modes(media);
            if modes.is_empty() {
                return Err(invalid(format!(
                    "`{}` cannot work from a clip; `mode` needs `ace-step-xl` or `ace-step`",
                    engine.name()
                )));
            }
            if !modes.contains(&mode) {
                return Err(invalid(format!(
                    "`mode: {}` is not available with `{}`; see `modes` in /v1/media/models",
                    mode.name(),
                    engine.name()
                )));
            }
            if clips.is_empty() {
                return Err(invalid(
                    "`mode` needs an audio file: send the request as multipart/form-data, with \
                     the file in `audio`",
                ));
            }
            if mode != Mode::Match && (request.loops || request.lyrics.is_some()) {
                return Err(invalid(format!(
                    "`loop` and `lyrics` do not go with `mode: {}`",
                    mode.name()
                )));
            }
            let options = ClipOptions {
                mode,
                duration: request.duration_seconds,
                start: request.start,
                end: request.end,
                strength: request.strength,
                instrument: request.instrument.clone(),
            };
            Some(music_clip::plan(&options, clips).map_err(invalid)?)
        }
        None => {
            if !clips.is_empty() {
                return Err(invalid(
                    "say what to do with the audio file in `mode`: extend, replace, restyle, \
                     match, merge, add or accompany",
                ));
            }
            let for_a_clip = [
                request.start.is_some(),
                request.end.is_some(),
                request.strength.is_some(),
                request.instrument.is_some(),
            ];
            if for_a_clip.contains(&true) {
                return Err(invalid(
                    "`start`, `end`, `strength` and `instrument` go with a `mode`",
                ));
            }
            None
        }
    };

    let style = request
        .style
        .as_deref()
        .map(music_styles::find)
        .transpose()
        .map_err(invalid)?;
    let mut meta = Meta::parse(
        request.bpm,
        request.time_signature.as_deref(),
        request.keyscale.as_deref(),
    )
    .map_err(invalid)?;
    // Only a track the composer plans takes them: a clip's own tempo and key are kept.
    let composed = engine.takes_lyrics() && matches!(request.mode, None | Some(Mode::Match));
    if !composed && !meta.is_empty() {
        return Err(invalid(
            "`bpm`, `time_signature` and `keyscale` need `ace-step-xl` or `ace-step` making a new \
             track: leave out `mode`, or use `mode: match`",
        ));
    }
    let planner = Planner::parse(
        request.planner.as_deref(),
        request.temperature,
        &media.music.ace,
    )
    .map_err(invalid)?;
    if !composed && !planner.is_default() {
        return Err(invalid(
            "`planner` and `temperature` need `ace-step-xl` or `ace-step` making a new track: \
             leave out `mode`, or use `mode: match`",
        ));
    }
    let guidance = guidance_of(&request, engine, composed, &media.music.ace).map_err(invalid)?;
    if composed && meta.bpm.is_none() {
        meta.bpm = style.map(|style| style.bpm);
    }

    let mut prompt = request.prompt.unwrap_or_default();
    if prompt.trim().is_empty() && style.is_none() {
        // Two modes say enough by themselves.
        match (request.mode, &request.instrument) {
            (Some(Mode::Merge), _) => prompt = MERGE_PROMPT.into(),
            (Some(Mode::Add), Some(instrument)) => {
                prompt = format!("{instrument} part that fits the music");
            }
            (Some(Mode::Accompany), _) => prompt = ACCOMPANY_PROMPT.into(),
            _ => {}
        }
    }
    if prompt.trim().is_empty() && style.is_none() {
        return Err(invalid("`prompt` is required"));
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err(invalid(format!(
            "`prompt` must be at most {MAX_PROMPT} characters"
        )));
    }
    // The style's words come first: the model weights the start of a description most.
    if let Some(style) = style {
        prompt = if prompt.trim().is_empty() {
            style.caption.to_string()
        } else {
            format!("{}, {}", style.caption, prompt.trim())
        };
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
    let range = if request.loops {
        if lyrics.is_some() {
            return Err(invalid(
                "`loop` is for instrumental music; leave out `lyrics`",
            ));
        }
        engine.loop_seconds(media).ok_or_else(|| {
            invalid(format!(
                "`{}` cannot make a track long enough to cut a loop from",
                engine.name()
            ))
        })?
    } else {
        engine.seconds(media)
    };
    // Work on a clip has its length from the clip; anything else is asked for.
    let planned_seconds = plan.as_ref().and_then(|plan| plan.seconds);
    let seconds = planned_seconds
        .or(request.duration_seconds)
        .unwrap_or_else(|| DEFAULT_SECONDS.min(*range.end()));
    if planned_seconds.is_none() && !range.contains(&seconds) {
        return Err(invalid(format!(
            "`duration_seconds` must be from {} to {} for {} `{}`",
            range.start(),
            range.end(),
            if request.loops {
                "a loop from"
            } else {
                "a track from"
            },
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
        loops: request.loops,
        clips: plan.map(|plan| plan.work),
        meta,
        planner,
        guidance,
        style: style.map(|style| style.name),
        finish,
        perform: None,
    })
}

/// The lowest and highest guidance a client may ask for.
const GUIDANCE_RANGE: std::ops::RangeInclusive<f64> = 1.0..=10.0;

/// The guidance of a job that renders with the 50-step schedule (the SFT model's new tracks,
/// an added instrument or an accompaniment), or `None` for one that does not take it.
fn guidance_of(
    request: &MusicRequest,
    engine: Engine,
    composed: bool,
    ace: &AceConfig,
) -> Result<Option<f64>, String> {
    if let Some(value) = request.guidance {
        if !GUIDANCE_RANGE.contains(&value) {
            return Err(format!(
                "`guidance` must be from {} to {}",
                GUIDANCE_RANGE.start(),
                GUIDANCE_RANGE.end()
            ));
        }
    }
    let adds = matches!(request.mode, Some(Mode::Add | Mode::Accompany));
    if adds || (composed && engine == Engine::AceXlSft) {
        return Ok(Some(request.guidance.unwrap_or(ace.guidance)));
    }
    if request.guidance.is_some() {
        return Err(
            "`guidance` needs `ace-step-xl-sft` making a new track, or the `add` or `accompany` \
             mode: the other models take none"
                .into(),
        );
    }
    Ok(None)
}

/// The lowest peak a client may ask for, in dB below full scale.
const LOWEST_PEAK_DBFS: f64 = -24.0;

/// The bit depth and peak level asked for, if the engine and the other options allow them.
fn finish_of(request: &MusicRequest, engine: Engine) -> Result<Finish, Rejected> {
    let depth = match request.bit_depth {
        None => Depth::Bits16,
        Some(bits) => Depth::from_bits(bits)
            .ok_or_else(|| invalid("`bit_depth` must be 16, 24 or 32 (32 is floating point)"))?,
    };
    if let Some(peak) = request.peak_dbfs {
        if !(LOWEST_PEAK_DBFS..=0.0).contains(&peak) {
            return Err(invalid(format!(
                "`peak_dbfs` must be from {LOWEST_PEAK_DBFS} to 0 (dB below full scale)"
            )));
        }
    }
    if depth != Depth::Bits16 {
        let why = if !matches!(engine, Engine::AceXl | Engine::AceXlSft | Engine::Ace) {
            Some("only the ACE-Step models make more than 16 bits")
        } else if request.format == Format::Ogg {
            Some("ogg is lossy; ask for wav")
        } else {
            None
        };
        if let Some(why) = why {
            return Err(invalid(format!(
                "`bit_depth: {}` is not available: {why}",
                depth.bits()
            )));
        }
    }
    Ok(Finish {
        depth,
        peak_dbfs: request.peak_dbfs,
    })
}
