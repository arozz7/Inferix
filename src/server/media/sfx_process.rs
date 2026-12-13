//! The Python worker that makes sound effects, with Stable Audio Open or MOSS-SoundEffect.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use serde_json::Value;
use tokio::process::Command;

use super::child_server::ChildServer;
use crate::config::{SfxConfig, MOSS_MODEL};

/// A clip and the seed that made it, which differs from the one asked for when the first
/// try came out silent.
pub(crate) struct Clip {
    pub wav: Bytes,
    pub seed: Option<i64>,
}

/// A running worker, with the model loaded.
pub(crate) struct SfxProcess {
    server: ChildServer,
}

impl SfxProcess {
    /// Start the worker for the sound model `model` and wait until it is loaded and answers.
    pub(crate) async fn start(sfx: &SfxConfig, model: &str) -> Result<Self> {
        let (python, timeout, engine_args) = engine(sfx, model)?;
        tracing::info!(model, python = %python.display(), "starting the sound effects worker");
        let mut command = Command::new(python);
        command
            // Unbuffered, so that the log shows what the worker says as it says it.
            .arg("-u")
            .arg(&sfx.worker)
            .args(engine_args)
            .arg("--port")
            .arg(sfx.internal_port.to_string());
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

    /// Make one clip from `body`.
    pub(crate) async fn generate(&self, body: &Value, timeout: Duration) -> Result<Clip> {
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
        let seed = response
            .headers()
            .get("x-seed")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse().ok());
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
        Ok(Clip { wav: bytes, seed })
    }

    pub(crate) async fn is_alive(&self) -> bool {
        self.server.is_alive().await
    }

    /// Stop the worker and wait until it has gone, so that its memory is free.
    pub(crate) async fn kill(&self) {
        self.server.kill().await;
    }
}

/// The Python, the startup limit and the worker arguments for `model`.
fn engine<'a>(sfx: &'a SfxConfig, model: &str) -> Result<(&'a Path, Duration, Vec<OsString>)> {
    if model == MOSS_MODEL {
        let moss = &sfx.moss;
        let python = moss
            .python
            .as_deref()
            .context("[media.sfx.moss] python is not set")?;
        let model_dir = moss
            .model_dir
            .as_deref()
            .context("[media.sfx.moss] model_dir is not set")?;
        let code_dir = moss
            .code_dir
            .as_deref()
            .context("[media.sfx.moss] code_dir is not set")?;
        let args = vec![
            "--engine".into(),
            "moss".into(),
            "--model-dir".into(),
            model_dir.into(),
            "--code-dir".into(),
            code_dir.into(),
            "--latent-margin".into(),
            moss.latent_margin_seconds.to_string().into(),
        ];
        return Ok((python, Duration::from_secs(moss.startup_timeout_secs), args));
    }
    let python = sfx
        .python
        .as_deref()
        .context("[media.sfx] python is not set")?;
    let model_dir = sfx
        .model_dir
        .as_deref()
        .context("[media.sfx] model_dir is not set")?;
    let args = vec![
        "--engine".into(),
        "stable".into(),
        "--model-dir".into(),
        model_dir.into(),
    ];
    Ok((python, Duration::from_secs(sfx.startup_timeout_secs), args))
}
