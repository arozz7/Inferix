//! The sample rate of the audio `/v1/audio/notes` returns. The notes are put into the recording
//! at 48 kHz; a lower rate is made afterwards, with `ffmpeg`, for games that keep small files.

use anyhow::{ensure, Result};
use axum::body::Bytes;

use super::music_loop::{self, Pcm};
use super::video_convert::Ffmpeg;

/// The rates that can be asked for, in Hz. The last is what the recording is held at.
pub(crate) const RATES: [u32; 5] = [22_050, 24_000, 32_000, 44_100, 48_000];

/// The rate of the reply when the request does not say.
pub(crate) const DEFAULT_RATE: u32 = 48_000;

/// The rate a request asks for. The error is for the client.
pub(crate) fn parse_rate(text: Option<&str>) -> Result<u32, String> {
    let Some(text) = text else {
        return Ok(DEFAULT_RATE);
    };
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|rate| RATES.contains(rate))
        .ok_or_else(|| {
            let rates: Vec<String> = RATES.iter().map(u32::to_string).collect();
            format!("`sample_rate` must be one of: {}", rates.join(", "))
        })
}

/// The arguments that turn a WAV on stdin into raw 16-bit samples at `rate` on stdout.
pub(crate) fn args(rate: u32, channels: u16) -> Vec<String> {
    [
        "-v",
        "error",
        "-f",
        "wav",
        "-i",
        "pipe:0",
        "-map",
        "0:a:0",
        "-ar",
        &rate.to_string(),
        "-ac",
        &channels.to_string(),
        "-f",
        "s16le",
        "pipe:1",
    ]
    .map(String::from)
    .to_vec()
}

/// `track` at `rate`, or as it is when it is at that rate already.
pub(crate) async fn at_rate(ffmpeg: &Ffmpeg, track: Pcm, rate: u32) -> Result<Pcm> {
    if track.rate == rate {
        return Ok(track);
    }
    let channels = track.channels;
    let wav = Bytes::from(music_loop::write(&track));
    let raw = ffmpeg.run(args(rate, channels), wav).await?;
    ensure!(
        raw.len() % (2 * usize::from(channels)) == 0 && !raw.is_empty(),
        "ffmpeg returned audio of the wrong shape"
    );
    let samples = raw
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    Ok(Pcm {
        rate,
        channels,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_defaults_to_48_khz_and_must_be_one_of_the_list() {
        assert_eq!(parse_rate(None), Ok(48_000));
        assert_eq!(parse_rate(Some(" 22050 ")), Ok(22_050));
        assert_eq!(parse_rate(Some("44100")), Ok(44_100));
        let error = parse_rate(Some("12345")).unwrap_err();
        assert!(
            error.contains("22050") && error.contains("48000"),
            "{error}"
        );
        assert!(parse_rate(Some("fast")).is_err());
    }

    #[test]
    fn ffmpeg_is_asked_for_raw_samples_at_the_rate_and_channels() {
        let args = args(24_000, 2);
        let after = |flag: &str| {
            let at = args.iter().position(|a| a == flag).unwrap();
            args[at + 1].as_str()
        };
        assert_eq!(after("-ar"), "24000");
        assert_eq!(after("-ac"), "2");
        assert_eq!(after("-f"), "wav");
        assert_eq!(args.last().map(String::as_str), Some("pipe:1"));
        assert!(args.contains(&"s16le".to_string()));
    }
}
