//! Reads an audio file that a client uploaded, as 48 kHz stereo, by way of `ffmpeg`.

use anyhow::Result;
use axum::body::Bytes;

use super::music_clip::MAX_SECONDS;
use super::music_loop::Pcm;
use super::video_convert::Ffmpeg;

/// What ACE-Step works at.
const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;

/// The audio files that are accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Container {
    Wav,
    Ogg,
    Mp3,
    Flac,
}

impl Container {
    /// The kind of file that `bytes` start like. File names and content types are not believed.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Some(Self::Wav),
            [b'O', b'g', b'g', b'S', ..] => Some(Self::Ogg),
            [b'f', b'L', b'a', b'C', ..] => Some(Self::Flac),
            [b'I', b'D', b'3', ..] => Some(Self::Mp3),
            // An MPEG audio frame with no tag in front of it.
            [0xFF, second, ..] if second & 0xE0 == 0xE0 => Some(Self::Mp3),
            _ => None,
        }
    }

    fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
        }
    }
}

/// The arguments that turn an upload on stdin into raw 16-bit samples on stdout.
///
/// The format is named and only the pipe may be read: left to itself `ffmpeg` guesses, and
/// some of what it can guess is a playlist that makes it open other files. Decoding stops
/// just past the longest clip that is accepted, however much the file unpacks to.
pub(crate) fn decode_args(container: Container) -> Vec<String> {
    let (rate, channels, limit) = (
        RATE.to_string(),
        CHANNELS.to_string(),
        (MAX_SECONDS + 1.0).to_string(),
    );
    [
        "-v",
        "error",
        "-protocol_whitelist",
        "pipe",
        "-f",
        container.ffmpeg_name(),
        "-i",
        "pipe:0",
        "-map",
        "0:a:0",
        "-t",
        &limit,
        "-f",
        "s16le",
        "-ar",
        &rate,
        "-ac",
        &channels,
        "pipe:1",
    ]
    .map(String::from)
    .to_vec()
}

/// The audio in `file`. The error is for the client.
pub(crate) async fn decode(ffmpeg: &Ffmpeg, file: Bytes) -> Result<Pcm, String> {
    let Some(container) = Container::of(&file) else {
        return Err("a clip must be a wav, ogg, mp3 or flac file".into());
    };
    let raw: Result<Vec<u8>> = ffmpeg.run(decode_args(container), file).await;
    let raw = raw.map_err(|error| {
        tracing::warn!(error = %format!("{error:#}"), "could not decode an uploaded clip");
        format!(
            "a clip could not be read as {}; is the file complete?",
            container.ffmpeg_name()
        )
    })?;
    Ok(Pcm {
        rate: RATE,
        channels: CHANNELS,
        samples: raw
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect(),
    })
}
