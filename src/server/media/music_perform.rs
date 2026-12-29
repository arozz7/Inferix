//! A guide track played again as a real instrument: `POST /v1/audio/perform`.
//!
//! A client sends a plain rendering of its notes (the guide) and gets back the same part,
//! with the same length, sample rate and channels, so that stems rendered one at a time
//! still line up. ACE-Step does it as a cover that starts from the guide itself. This checks
//! the request and fits the result to the guide; nothing here runs the model.

use axum::body::Bytes;
use base64::Engine as _;
use serde::Deserialize;

use super::images::{invalid, Rejected};
use super::music::{Engine, Format, MusicJob};
use super::music_clip::{ClipWork, Mode, Task, MAX_SECONDS};
use super::music_loop::Pcm;
use super::music_meta::Meta;
use super::music_planner::Planner;
use super::music_wav::{self, Audio, Depth, Finish};
use super::video_convert::Ffmpeg;
use crate::config::MediaConfig;

/// How much of the guide the render starts from at `strength` 0 and at 1. Above the first the
/// result is hardly more than the guide; below the second the timing starts to wander.
const STRICT: f64 = 0.5;
const FREE: f64 = 0.15;
const MAX_PROMPT: usize = 500;
/// The largest request: ten minutes of 16 or 24-bit stereo at 44.1 kHz, as base64.
pub(crate) const MAX_REQUEST_BYTES: usize = 256 * 1024 * 1024;
const MIN_GUIDE_SECONDS: f64 = 0.1;
/// Silence laid after the guide, because the renderer rounds the length of its track.
const TAIL_SECONDS: f64 = 1.0;
/// The guide is padded to at least this, the shortest track ACE-Step is known to make well.
const MIN_RENDERED_SECONDS: f64 = 10.0;
/// The sample rates a guide may have.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
/// The loudest a sample of the result may be.
const CEILING: f32 = 0.999;

/// What the result has to match.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fit {
    pub rate: u32,
    pub channels: u16,
    /// Samples per channel.
    pub frames: usize,
    /// The level of the guide, as the root mean square of its samples.
    pub rms: f32,
}

/// What a performance job needs beyond an ordinary music job.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Performance {
    pub strength: f64,
    pub fit: Fit,
}

/// A checked request whose guide has yet to be decoded for the model.
#[derive(Debug)]
pub(crate) struct Checked {
    pub guide: Bytes,
    job: MusicJob,
}

impl Checked {
    /// The job, given the guide as `ffmpeg` decoded it for the model.
    pub(crate) fn into_job(self, mut decoded: Pcm) -> MusicJob {
        let rate = f64::from(decoded.rate);
        let channels = usize::from(decoded.channels);
        let frames = decoded.samples.len() / channels;
        let with_tail = frames + (TAIL_SECONDS * rate) as usize;
        let padded = with_tail.max((MIN_RENDERED_SECONDS * rate) as usize);
        decoded.samples.resize(padded * channels, 0);
        let mut job = self.job;
        if let Some(clips) = job.clips.as_mut() {
            clips.source = Some(std::sync::Arc::new(decoded));
        }
        job
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PerformRequest {
    guide_wav_base64: String,
    instrument_prompt: String,
    bpm: Option<f64>,
    keyscale: Option<String>,
    strength: Option<f64>,
    model: Option<String>,
    seed: Option<i64>,
}

/// Can this server play a guide again? It takes ACE-Step XL, and `ffmpeg` for the rates.
pub(crate) fn is_offered(media: &MediaConfig) -> bool {
    media.ffmpeg_path.is_some() && Engine::available(media).contains(&Engine::AceXl)
}

/// Check a request. The guide must be a WAV, because the result is fitted to it.
pub(crate) fn check(
    body: &[u8],
    media: &MediaConfig,
    random_seed: i64,
) -> Result<Checked, Rejected> {
    if !is_offered(media) {
        return Err(Rejected::NotConfigured);
    }
    let request: PerformRequest =
        serde_json::from_slice(body).map_err(|e| invalid(format!("invalid request: {e}")))?;
    let engine = Engine::AceXl;
    if request.model.as_deref().is_some_and(|m| m != engine.name()) {
        return Err(invalid(format!("`model` must be `{}`", engine.name())));
    }
    let prompt = request.instrument_prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT {
        return Err(invalid(format!(
            "`instrument_prompt` must be from 1 to {MAX_PROMPT} characters"
        )));
    }
    let strength = request.strength.unwrap_or(0.0);
    if !(0.0..=1.0).contains(&strength) {
        return Err(invalid("`strength` must be from 0 (strict) to 1 (freer)"));
    }
    let meta = Meta::parse(request.bpm, None, request.keyscale.as_deref()).map_err(invalid)?;
    let planner = Planner::parse(None, None, &media.music.ace).map_err(invalid)?;
    let guide = base64::engine::general_purpose::STANDARD
        .decode(request.guide_wav_base64.as_bytes())
        .map_err(|_| invalid("`guide_wav_base64` is not base64"))?;
    let fit = fit_of(&guide).map_err(invalid)?;
    let seconds = fit.frames as f64 / f64::from(fit.rate);
    let noise = STRICT - (STRICT - FREE) * strength;
    let job = MusicJob {
        engine,
        prompt,
        lyrics: None,
        seconds,
        seed: request
            .seed
            .filter(|seed| *seed >= 0)
            .unwrap_or(random_seed),
        format: Format::Wav,
        loops: false,
        clips: Some(ClipWork {
            mode: Mode::Perform,
            task: Task::Perform { noise },
            source: None,
            reference: None,
        }),
        meta,
        planner,
        guidance: None,
        style: None,
        finish: Finish::default(),
        perform: Some(Performance { strength, fit }),
    };
    Ok(Checked {
        guide: guide.into(),
        job,
    })
}

fn fit_of(guide: &[u8]) -> Result<Fit, String> {
    let audio = music_wav::read(guide).map_err(|why| {
        format!("the guide must be a WAV of 16-bit or 24-bit integers or 32-bit floats: {why}")
    })?;
    if !(1..=2).contains(&audio.channels) {
        return Err("the guide must be mono or stereo".into());
    }
    if !RATES.contains(&audio.rate) {
        return Err(format!(
            "the guide's sample rate must be from {} to {} Hz",
            RATES.start(),
            RATES.end()
        ));
    }
    let frames = audio.samples.len() / usize::from(audio.channels);
    let seconds = frames as f64 / f64::from(audio.rate);
    let longest = MAX_SECONDS - TAIL_SECONDS;
    if !(MIN_GUIDE_SECONDS..=longest).contains(&seconds) {
        return Err(format!(
            "the guide must be from {MIN_GUIDE_SECONDS} to {longest} seconds long"
        ));
    }
    Ok(Fit {
        rate: audio.rate,
        channels: audio.channels,
        frames,
        rms: rms(&audio.samples),
    })
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Cut or fill `audio`, already at the guide's rate and channels, to the guide's length and
/// give it the guide's level, so that stems keep their balance.
pub(crate) fn fitted(mut audio: Audio, fit: &Fit) -> Audio {
    audio
        .samples
        .resize(fit.frames * usize::from(fit.channels), 0.0);
    let level = rms(&audio.samples);
    if level > 0.0 {
        let peak = music_wav::peak(&audio);
        let gain = (fit.rms / level).min(CEILING / peak);
        audio.samples.iter_mut().for_each(|s| *s *= gain);
    }
    audio
}

/// The arguments that turn a WAV on stdin into raw floating-point samples at the guide's
/// rate and channels.
pub(super) fn resample_args(fit: &Fit) -> Vec<String> {
    let (rate, channels) = (fit.rate.to_string(), fit.channels.to_string());
    [
        "-v",
        "error",
        "-protocol_whitelist",
        "pipe",
        "-f",
        "wav",
        "-i",
        "pipe:0",
        "-map",
        "0:a:0",
        "-f",
        "f32le",
        "-ar",
        &rate,
        "-ac",
        &channels,
        "pipe:1",
    ]
    .map(String::from)
    .to_vec()
}

/// The rendered track as the client gets it: a 16-bit WAV that matches the guide.
pub(crate) async fn deliver(ffmpeg: &Ffmpeg, rendered: Bytes, fit: Fit) -> anyhow::Result<Bytes> {
    let raw = ffmpeg.run(resample_args(&fit), rendered).await?;
    let written = tokio::task::spawn_blocking(move || {
        let audio = Audio {
            rate: fit.rate,
            channels: fit.channels,
            samples: raw
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect(),
        };
        music_wav::write(&fitted(audio, &fit), Depth::Bits16)
    });
    Ok(written.await?.into())
}
