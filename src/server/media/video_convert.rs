//! Turns the WebM clip that `sd-server` writes into Ogg Theora (`.ogv`), the one video
//! format Godot 4 plays, by running `ffmpeg`.
//!
//! The clip goes in and out through pipes, so nothing is written to disk. The settings drop
//! all metadata (and `ffmpeg`'s own version tag), so the clip carries nothing but the
//! encoder name.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use axum::body::Bytes;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::video::VideoFormat;
use crate::config::MediaConfig;

/// Longest wait for one conversion. A 4-second clip takes about 3 seconds.
const TIMEOUT: Duration = Duration::from_secs(300);
/// Every Ogg file starts with this.
const OGG_MAGIC: &[u8] = b"OggS";

/// Makes an Ogg Theora clip from a WebM one, so that tests can stand in for `ffmpeg`.
pub(crate) trait Converter {
    async fn to_ogv(&self, webm: Bytes) -> Result<Bytes>;
}

/// `ffmpeg`, built with `libtheora`.
pub(crate) struct Ffmpeg {
    program: PathBuf,
    quality: u32,
}

impl Ffmpeg {
    /// The converter the settings describe, if `ffmpeg_path` is set.
    pub(crate) fn from_config(media: &MediaConfig) -> Option<Self> {
        Some(Self {
            program: media.ffmpeg_path.clone()?,
            quality: media.theora_quality.min(10),
        })
    }

    /// The arguments: WebM on stdin, Ogg Theora on stdout, with Vorbis sound if the clip has
    /// any, and no metadata.
    pub(super) fn args(&self) -> Vec<String> {
        [
            "-v",
            "error",
            "-i",
            "pipe:0",
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-c:v",
            "libtheora",
            "-q:v",
            &self.quality.to_string(),
            "-c:a",
            "libvorbis",
            "-q:a",
            "4",
            "-map_metadata",
            "-1",
            "-fflags",
            "+bitexact",
            "-flags:v",
            "+bitexact",
            "-flags:a",
            "+bitexact",
            "-f",
            "ogg",
            "pipe:1",
        ]
        .map(String::from)
        .to_vec()
    }
}

/// The arguments that turn a WAV on stdin into Ogg Vorbis on stdout, with no metadata.
pub(super) fn audio_args() -> Vec<String> {
    [
        "-v",
        "error",
        "-f",
        "wav",
        "-i",
        "pipe:0",
        "-map",
        "0:a:0",
        "-c:a",
        "libvorbis",
        "-q:a",
        "6",
        "-map_metadata",
        "-1",
        "-fflags",
        "+bitexact",
        "-flags:a",
        "+bitexact",
        "-f",
        "ogg",
        "pipe:1",
    ]
    .map(String::from)
    .to_vec()
}

/// Run `attempt`, and once more if it fails. ffmpeg's Vorbis encoder has crashed on a track
/// that it then encoded without trouble, and by then the track has been generated.
pub(super) async fn once_more<T, F, Fut>(mut attempt: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    match attempt().await {
        Ok(done) => Ok(done),
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "ffmpeg failed; trying once more");
            attempt().await
        }
    }
}

impl Converter for Ffmpeg {
    async fn to_ogv(&self, webm: Bytes) -> Result<Bytes> {
        self.convert(self.args(), webm).await
    }
}

impl Ffmpeg {
    /// A WAV track as Ogg Vorbis, the music format Godot streams.
    pub(crate) async fn to_ogg_audio(&self, wav: Bytes) -> Result<Bytes> {
        once_more(|| self.convert(audio_args(), wav.clone())).await
    }

    async fn convert(&self, args: Vec<String>, input: Bytes) -> Result<Bytes> {
        check_ogg(self.run(args, input).await?).map(Bytes::from)
    }

    /// Run ffmpeg with `args`, feed it `input`, and return what it writes.
    pub(super) async fn run(&self, args: Vec<String>, input: Bytes) -> Result<Vec<u8>> {
        let mut child = Command::new(&self.program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("ffmpeg did not start")?;
        let mut stdin = child.stdin.take().context("ffmpeg has no input")?;
        // Written on its own task: ffmpeg writes its output while it is still reading.
        let feed = tokio::spawn(async move {
            let written = stdin.write_all(&input).await;
            drop(stdin);
            written
        });
        let output = tokio::time::timeout(TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| anyhow!("ffmpeg took longer than {} s", TIMEOUT.as_secs()))?
            .context("ffmpeg did not finish")?;
        // A write error means ffmpeg stopped reading; its own message says why.
        let _ = feed.await;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            bail!("ffmpeg failed ({}): {}", output.status, said.trim());
        }
        Ok(output.stdout)
    }
}

fn check_ogg(clip: Vec<u8>) -> Result<Vec<u8>> {
    if clip.starts_with(OGG_MAGIC) {
        Ok(clip)
    } else {
        bail!("ffmpeg made no Ogg file")
    }
}

/// The clip in the format asked for. A WebM is passed on as `sd-server` wrote it.
pub(crate) async fn in_format<C: Converter>(
    converter: Option<&C>,
    format: VideoFormat,
    clip: Bytes,
) -> Result<Bytes> {
    match format {
        VideoFormat::Webm => Ok(clip),
        VideoFormat::Ogv => match converter {
            Some(converter) => converter.to_ogv(clip).await,
            None => bail!("ogv was asked for but ffmpeg is not set up"),
        },
    }
}
