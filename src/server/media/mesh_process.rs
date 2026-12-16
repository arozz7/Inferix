//! Runs the image-to-3D script once. It reads and writes files, so each run gets a folder
//! of its own, which is removed afterwards.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use tokio::process::Command;

use super::mesh::MeshOptions;
use crate::config::MeshConfig;

/// All the script is given of this process's environment: enough to start Python and find
/// the GPU. Nothing else, so that no key or token reaches third-party code this way.
const KEPT: [&str; 7] = [
    "SYSTEMROOT",
    "PATH",
    "TEMP",
    "TMP",
    "HOME",
    "LD_LIBRARY_PATH",
    "CUDA_VISIBLE_DEVICES",
];
/// Every binary glTF file starts with this.
const GLB_MAGIC: &[u8] = b"glTF";

/// TripoSR, through Python.
#[derive(Debug, Clone)]
pub(crate) struct TripoSr {
    python: PathBuf,
    script: PathBuf,
    code: PathBuf,
    model: PathBuf,
    limit: Duration,
}

impl TripoSr {
    /// The generator the settings describe, if they are complete.
    pub(crate) fn from_config(config: &MeshConfig) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.script.clone(),
            code: config.code_dir.clone()?,
            model: config.model_dir.clone()?,
            limit: Duration::from_secs(config.timeout_secs),
        })
    }

    /// A `.glb` of the object in `picture`, a PNG, JPEG or WebP with transparency.
    pub(crate) async fn make(&self, picture: Bytes, options: &MeshOptions) -> Result<Bytes> {
        let folder = std::env::temp_dir().join(format!("inferix-3d-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, &picture, options).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, "could not remove the 3D job's folder");
        }
        result
    }

    async fn run_in(&self, folder: &Path, picture: &[u8], options: &MeshOptions) -> Result<Bytes> {
        // The script reads the format from the content, whatever the name says.
        let (input, output) = (folder.join("in.png"), folder.join("out.glb"));
        tokio::fs::write(&input, picture).await?;
        let mut command = Command::new(&self.python);
        command.env_clear();
        // Without a home directory, the libraries make their cache in the working directory.
        command.env("HF_HOME", folder);
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
            .arg("-I")
            .arg(&self.script)
            .arg("--code")
            .arg(&self.code)
            .arg("--model")
            .arg(&self.model)
            .arg("--image")
            .arg(&input)
            .arg("--out")
            .arg(&output)
            .arg("--triangles")
            .arg(options.triangles.to_string())
            .arg("--resolution")
            .arg(options.resolution.to_string())
            .arg("--threshold")
            .arg(options.threshold.to_string())
            .arg("--texture")
            .arg(options.texture.to_string())
            .arg("--height")
            .arg(options.height.to_string())
            .stdin(Stdio::null())
            .kill_on_drop(true);
        // Dropping the future, on a timeout, stops the script.
        let Ok(finished) = tokio::time::timeout(self.limit, command.output()).await else {
            bail!("the 3D model was not done within {:?}", self.limit);
        };
        let finished = finished.context("the 3D script did not start")?;
        if !finished.status.success() {
            let said = String::from_utf8_lossy(&finished.stderr);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            tracing::warn!(output = last.unwrap_or(""), "image to 3D failed");
            bail!(
                "the 3D model could not be made ({}); see the server log",
                finished.status
            );
        }
        let model = tokio::fs::read(&output)
            .await
            .context("the 3D script wrote no model")?;
        if !model.starts_with(GLB_MAGIC) {
            bail!("the 3D script did not write a .glb file");
        }
        Ok(model.into())
    }
}
