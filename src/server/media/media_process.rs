//! The server that holds the GPU while it is lent to media work.

use std::path::Path;

use anyhow::{bail, Result};

use super::sd_process::SdProcess;
use super::sfx_process::SfxProcess;
use crate::config::{MediaConfig, MediaKind, MediaModel};

/// An image server or the sound effects worker.
pub(crate) enum MediaProcess {
    Image(SdProcess),
    Sound(SfxProcess),
    /// Nothing: the GPU is held for programs that load their own model and exit.
    Idle,
}

/// What holds the GPU while a music program runs. It has a name of its own, so that taking
/// the GPU for it stops whatever model was loaded before and frees its memory.
pub(crate) fn music_holder() -> MediaModel {
    MediaModel {
        name: "music".to_string(),
        kind: MediaKind::Music,
        ..MediaModel::default()
    }
}

impl MediaProcess {
    /// Start what `model` needs. `output_dir` is where `sd-server` keeps its pictures.
    pub(crate) async fn start(
        media: &MediaConfig,
        model: &MediaModel,
        output_dir: &Path,
    ) -> Result<Self> {
        match model.kind {
            MediaKind::Image | MediaKind::Video => Ok(Self::Image(
                SdProcess::start(media, model, output_dir).await?,
            )),
            MediaKind::Sound => Ok(Self::Sound(
                SfxProcess::start(&media.sfx, &model.name).await?,
            )),
            MediaKind::Music => Ok(Self::Idle),
        }
    }

    /// The image server, or an error if the GPU holds something else.
    pub(crate) fn image(&self) -> Result<&SdProcess> {
        match self {
            Self::Image(process) => Ok(process),
            Self::Sound(_) => bail!("the GPU holds the sound effects model, not an image model"),
            Self::Idle => bail!("the GPU is held for music, not an image model"),
        }
    }

    /// The sound effects worker, or an error if the GPU holds something else.
    pub(crate) fn sound(&self) -> Result<&SfxProcess> {
        match self {
            Self::Sound(process) => Ok(process),
            Self::Image(_) => bail!("the GPU holds an image model, not the sound effects model"),
            Self::Idle => bail!("the GPU is held for music, not the sound effects model"),
        }
    }

    pub(crate) async fn is_alive(&self) -> bool {
        match self {
            Self::Image(process) => process.is_alive().await,
            Self::Sound(process) => process.is_alive().await,
            Self::Idle => true,
        }
    }

    /// Stop the server and wait until it has gone.
    pub(crate) async fn kill(&self) {
        match self {
            Self::Image(process) => process.kill().await,
            Self::Sound(process) => process.kill().await,
            Self::Idle => {}
        }
    }
}
