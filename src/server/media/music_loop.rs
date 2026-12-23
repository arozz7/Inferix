//! Cuts a seamless loop out of a generated track.
//!
//! A track's beginning and ending are the wrong material: models fade in and out. So a
//! longer track is generated and the loop is cut from its middle. The few seconds that
//! follow the cut are blended into the loop's start, which makes the first sample of the
//! loop the one that originally came after its last.

use std::f64::consts::FRAC_PI_2;

use anyhow::{bail, ensure, Context, Result};
use axum::body::Bytes;

use super::music_wav::{self, Audio, Depth};

/// Seconds left out at the start of the generated track.
pub(crate) const SKIP_SECONDS: f64 = 8.0;
/// Seconds over which the end of the loop blends into its start.
pub(crate) const FADE_SECONDS: f64 = 4.0;
/// Seconds left unused at the end of the generated track, where it may be fading out.
pub(crate) const SPARE_SECONDS: f64 = 8.0;
/// How much longer than the loop the generated track has to be.
pub(crate) const EXTRA_SECONDS: f64 = SKIP_SECONDS + FADE_SECONDS + SPARE_SECONDS;

/// 16-bit audio, with the channels interleaved.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

/// A loop of `seconds`, cut from the track in `wav`, as a WAV. A track that is to be finished
/// (see `music_wav`) comes as 16-bit, 24-bit or floating-point audio and goes back as floating
/// point, so nothing is lost before the last step; any other track is 16-bit all the way.
pub(crate) fn as_loop(wav: &[u8], seconds: f64, float: bool) -> Result<Bytes> {
    if float {
        let track = music_wav::read(wav).map_err(anyhow::Error::msg)?;
        let samples = cut_samples(&track.samples, track.rate, track.channels, seconds, 1.0)?;
        let cut = Audio {
            rate: track.rate,
            channels: track.channels,
            samples: samples.iter().map(|&s| s as f32).collect(),
        };
        return Ok(music_wav::write(&cut, Depth::Float32).into());
    }
    Ok(write(&cut(&read(wav)?, seconds)?).into())
}

/// A loop of `seconds`, cut from `track`.
pub(super) fn cut(track: &Pcm, seconds: f64) -> Result<Pcm> {
    let full_scale = f64::from(i16::MAX);
    let blended = cut_samples(
        &track.samples,
        track.rate,
        track.channels,
        seconds,
        full_scale,
    )?;
    Ok(Pcm {
        rate: track.rate,
        channels: track.channels,
        samples: blended.iter().map(|s| s.round() as i16).collect(),
    })
}

/// The samples of a loop of `seconds` cut from `track`, as numbers where `full_scale` is the
/// loudest a sample may be.
fn cut_samples<T: Copy + Into<f64>>(
    track: &[T],
    rate: u32,
    channels: u16,
    seconds: f64,
    full_scale: f64,
) -> Result<Vec<f64>> {
    let channels = usize::from(channels);
    let samples_in = |seconds: f64| (seconds * f64::from(rate)).round() as usize * channels;
    let (start, length, fade) = (
        samples_in(SKIP_SECONDS),
        samples_in(seconds),
        samples_in(FADE_SECONDS),
    );
    ensure!(
        fade <= length && track.len() >= start + length + fade,
        "the generated track is too short to cut a loop from"
    );
    let body = &track[start..start + length];
    let after = &track[start + length..start + length + fade];

    let mut blended: Vec<f64> = body.iter().map(|&s| s.into()).collect();
    let steps = (fade / channels).saturating_sub(1).max(1) as f64;
    for (index, sample) in blended[..fade].iter_mut().enumerate() {
        // Equal power: the two are different music, so their energies add.
        let angle = (index / channels) as f64 / steps * FRAC_PI_2;
        *sample = *sample * angle.sin() + after[index].into() * angle.cos();
    }
    // Turned down as a whole where the blend is too loud: clipping would click at the join.
    let peak = blended.iter().fold(0.0_f64, |peak, s| peak.max(s.abs()));
    let gain = (full_scale / peak).min(1.0);
    blended.iter_mut().for_each(|s| *s *= gain);
    Ok(blended)
}

/// The audio of a 16-bit PCM WAV file.
pub(super) fn read(wav: &[u8]) -> Result<Pcm> {
    ensure!(
        wav.len() >= 12 && &wav[..4] == b"RIFF" && &wav[8..12] == b"WAVE",
        "not a WAV file"
    );
    let mut format = None;
    let mut rest = &wav[12..];
    while rest.len() >= 8 {
        let size = u32::from_le_bytes(rest[4..8].try_into()?) as usize;
        let body = &rest[8..];
        let body = &body[..size.min(body.len())];
        match &rest[..4] {
            b"fmt " => {
                ensure!(body.len() >= 16, "the WAV format chunk is too short");
                let kind = u16::from_le_bytes(body[..2].try_into()?);
                let channels = u16::from_le_bytes(body[2..4].try_into()?);
                let rate = u32::from_le_bytes(body[4..8].try_into()?);
                let bits = u16::from_le_bytes(body[14..16].try_into()?);
                ensure!(
                    kind == 1 && bits == 16 && channels > 0,
                    "the WAV is not 16-bit PCM"
                );
                format = Some((rate, channels));
            }
            b"data" => {
                let (rate, channels) = format.context("the WAV has audio before its format")?;
                let samples = body
                    .chunks_exact(2)
                    .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                    .collect();
                return Ok(Pcm {
                    rate,
                    channels,
                    samples,
                });
            }
            _ => {}
        }
        // Chunks start on even offsets.
        let next = 8 + size + size % 2;
        rest = rest.get(next..).unwrap_or_default();
    }
    bail!("the WAV has no audio in it")
}

/// `pcm` as a WAV file.
pub(crate) fn write(pcm: &Pcm) -> Vec<u8> {
    let bytes = pcm.samples.len() as u32 * 2;
    let frame = pcm.channels * 2;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&pcm.channels.to_le_bytes());
    wav.extend_from_slice(&pcm.rate.to_le_bytes());
    wav.extend_from_slice(&(pcm.rate * u32::from(frame)).to_le_bytes());
    wav.extend_from_slice(&frame.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    for sample in &pcm.samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}
