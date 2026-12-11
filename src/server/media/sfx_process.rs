//! The Python worker that makes sound effects with Stable Audio Open.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use serde_json::Value;
use tokio::process::Command;

use super::child_server::ChildServer;
use crate::config::SfxConfig;

/// A running worker, with the model loaded.
pub(crate) struct SfxProcess {
    server: ChildServer,
}

impl SfxProcess {
    /// Start the worker and wait until the model is loaded and it answers.
    pub(crate) async fn start(sfx: &SfxConfig) -> Result<Self> {
        let python = sfx
            .python
            .as_deref()
            .context("[media.sfx] python is not set")?;
        let model_dir = sfx
            .model_dir
            .as_deref()
            .context("[media.sfx] model_dir is not set")?;
        tracing::info!(python = %python.display(), "starting the sound effects worker");
        let mut command = Command::new(python);
        command
            // Unbuffered, so that the log shows what the worker says as it says it.
            .arg("-u")
            .arg(&sfx.worker)
            .arg("--model-dir")
            .arg(model_dir)
            .arg("--port")
            .arg(sfx.internal_port.to_string());
        let timeout = Duration::from_secs(sfx.startup_timeout_secs);
        let server = ChildServer::start(
            command,
            "sound effects worker",
            sfx.internal_port,
            "/health",
            timeout,
        )
        .await?;
        Ok(SfxProcess { server })
    }

    /// Make one clip from `body` and return it as a WAV file.
    pub(crate) async fn generate(&self, body: &Value, timeout: Duration) -> Result<Bytes> {
        let response = self
            .server
            .client
            .post(self.server.url("/generate"))
            .json(body)
            .timeout(timeout)
            .send()
            .await
            .context("request to the sound effects worker failed")?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .context("the sound effects worker sent an unreadable answer")?;
        if !status.is_success() {
            bail!(
                "the sound effects worker answered {status}: {}",
                String::from_utf8_lossy(&bytes)
            );
        }
        Ok(bytes)
    }

    pub(crate) async fn is_alive(&self) -> bool {
        self.server.is_alive().await
    }

    /// Stop the worker and wait until it has gone, so that its memory is free.
    pub(crate) async fn kill(&self) {
        self.server.kill().await;
    }
}
