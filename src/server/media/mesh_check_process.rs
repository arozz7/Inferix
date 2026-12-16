//! Runs the 3D check script once for a model. The picture and the `.glb` go into a folder
//! of their own, which is removed afterwards, and the score comes back on stdout.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use tokio::process::Command;

use super::mesh_check::read_score;
use crate::config::MediaConfig;

/// DINOv3 and a small renderer, through Python.
#[derive(Debug, Clone)]
pub(crate) struct Checker {
    python: PathBuf,
    script: PathBuf,
    model: PathBuf,
    limit: Duration,
}

impl Checker {
    /// The checker the settings describe. It uses the Python and the model of
    /// `[media.similarity]`, so without those there is none.
    pub(crate) fn from_config(media: &MediaConfig) -> Option<Self> {
        Some(Self {
            python: media.similarity.python.clone()?,
            script: media.mesh.check.script.clone(),
            model: media.similarity.model.clone()?,
            limit: Duration::from_secs(media.mesh.check.timeout_secs),
        })
    }

    /// How much the model in `glb` looks like the object in `picture`, from -1 to 1.
    pub(crate) async fn score(&self, picture: &Bytes, glb: &Bytes) -> Result<f32> {
        let folder = std::env::temp_dir().join(format!("inferix-check-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, picture, glb).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, "could not remove the 3D check's folder");
        }
        result
    }

    async fn run_in(&self, folder: &Path, picture: &[u8], glb: &[u8]) -> Result<f32> {
        // The script reads the picture's format from its content.
        let (picture_path, glb_path) = (folder.join("picture"), folder.join("model.glb"));
        tokio::fs::write(&picture_path, picture).await?;
        tokio::fs::write(&glb_path, glb).await?;
        let mut command = Command::new(&self.python);
        command
            .arg("-I")
            .arg(&self.script)
            .arg("--model")
            .arg(&self.model)
            .arg(&picture_path)
            .arg(&glb_path)
            .stdin(Stdio::null())
            // Dropping the future, on a timeout, stops the script.
            .kill_on_drop(true);
        let Ok(finished) = tokio::time::timeout(self.limit, command.output()).await else {
            bail!("the model was not checked within {:?}", self.limit);
        };
        let finished = finished.context("the check script did not start")?;
        if !finished.status.success() {
            let said = String::from_utf8_lossy(&finished.stderr);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            bail!("the check script failed: {}", last.unwrap_or("no message"));
        }
        read_score(&finished.stdout)
    }
}
