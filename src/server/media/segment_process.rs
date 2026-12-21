//! The Python worker that selects things in a picture with SAM 3. It keeps the model loaded
//! between requests, for as long as it holds the GPU.

use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::Value;
use tokio::process::Command;

use super::child_server::ChildServer;
use crate::config::SegmentConfig;

/// A running worker, with the model loaded.
pub(crate) struct SegmentProcess {
    server: ChildServer,
}

impl SegmentProcess {
    /// Start the worker and wait until the model is loaded and it answers.
    pub(crate) async fn start(config: &SegmentConfig) -> Result<Self> {
        let python = config
            .python
            .as_deref()
            .context("[media.segment] python is not set")?;
        let weights = config
            .weights
            .as_deref()
            .context("[media.segment] weights is not set")?;
        tracing::info!(python = %python.display(), "starting the segmentation worker");
        let mut command = Command::new(python);
        command
            // Unbuffered, so that the log shows what the worker says as it says it.
            .arg("-u")
            .arg(&config.worker)
            .arg("--weights")
            .arg(weights)
            .arg("--port")
            .arg(config.internal_port.to_string());
        let server = ChildServer::start(
            command,
            "segmentation worker",
            config.internal_port,
            "/health",
            Duration::from_secs(config.startup_timeout_secs),
        )
        .await?;
        Ok(Self { server })
    }

    /// Ask for the masks of one picture and prompt; `body` is from `segment::worker_body`.
    pub(crate) async fn segment(&self, body: &Value, timeout: Duration) -> Result<Value> {
        let response = self
            .server
            .client
            .post(self.server.url("/segment"))
            .json(body)
            .timeout(timeout)
            .send()
            .await
            .context("request to the segmentation worker failed")?;
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .context("the segmentation worker sent an unreadable answer")?;
        if !status.is_success() {
            bail!(
                "the segmentation worker answered {status}: {}",
                String::from_utf8_lossy(&bytes)
            );
        }
        serde_json::from_slice(&bytes).context("the segmentation worker's answer is not JSON")
    }

    pub(crate) async fn is_alive(&self) -> bool {
        self.server.is_alive().await
    }

    /// Stop the worker and wait until it has gone, so that its memory is free.
    pub(crate) async fn kill(&self) {
        self.server.kill().await;
    }
}
