//! Runs `sd-cli` once to upscale a picture. It reads and writes files, so each run gets a
//! folder of its own, which is removed afterwards.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use tokio::process::Command;
use tokio::sync::Semaphore;

use super::upscale::{Device, Upscaler};
use crate::config::UpscaleConfig;

/// A run uses all of one device, so pictures take turns.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);

/// Real-ESRGAN, through stable-diffusion.cpp.
#[derive(Debug, Clone)]
pub(crate) struct Esrgan {
    program: PathBuf,
    model: PathBuf,
    device: Device,
    limit: Duration,
}

impl Esrgan {
    /// The upscaler the settings describe, if a program and a model are set.
    pub(crate) fn from_config(config: &UpscaleConfig, device: Device) -> Option<Self> {
        Some(Self {
            program: config.sd_cli_path.clone()?,
            model: config.model.clone()?,
            device,
            limit: Duration::from_secs(config.timeout_secs),
        })
    }

    async fn run_in(&self, folder: &Path, png: &[u8]) -> Result<Bytes> {
        let (input, output) = (folder.join("in.png"), folder.join("out.png"));
        tokio::fs::write(&input, png).await?;
        let backend = match self.device {
            Device::Cpu => "cpu",
            Device::Gpu => "cuda0",
        };
        let mut command = Command::new(&self.program);
        command
            .args(["-M", "upscale", "--disable-image-metadata", "--backend"])
            .arg(backend)
            .arg("--upscale-model")
            .arg(&self.model)
            .arg("-i")
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        // Dropping the future, on a timeout or a client gone, stops the program.
        let Ok(finished) = tokio::time::timeout(self.limit, command.output()).await else {
            bail!("upscaling was not done within {:?}", self.limit);
        };
        let finished = finished.context("sd-cli did not start")?;
        if !finished.status.success() {
            let said = String::from_utf8_lossy(&finished.stderr);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            tracing::warn!(output = last.unwrap_or(""), "upscaling failed");
            bail!("upscaling failed ({}); see the server log", finished.status);
        }
        let picture = tokio::fs::read(&output)
            .await
            .context("sd-cli wrote no picture")?;
        Ok(picture.into())
    }
}

impl Upscaler for Esrgan {
    /// Always four times the size, whatever `scale` is.
    async fn upscale(&self, png: Bytes, _scale: u32) -> Result<Bytes> {
        let _turn = ONE_AT_A_TIME.acquire().await?;
        let folder = std::env::temp_dir().join(format!("inferix-upscale-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, &png).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, "could not remove the upscaling folder");
        }
        result
    }
}
