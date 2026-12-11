//! A managed `sd-server` child process, serving one image model.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use reqwest::multipart::{Form, Part};
use serde_json::Value;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::config::{MediaConfig, MediaModel};
use crate::server::llama_output::forward_sd_output;
use crate::server::llama_process::check_port_available;
use crate::server::media::images::from_sdapi;

/// Pause between looks at whether the server is up.
const READY_CHECK: Duration = Duration::from_millis(500);

/// A running `sd-server`.
pub(crate) struct SdProcess {
    child: Mutex<Child>,
    base_url: String,
    client: reqwest::Client,
}

impl SdProcess {
    /// Start the server for `model` and wait until it answers.
    pub(crate) async fn start(
        media: &MediaConfig,
        model: &MediaModel,
        output_dir: &Path,
    ) -> Result<Self> {
        let binary = media
            .sd_server_path
            .as_deref()
            .context("[media] sd_server_path is not set")?;
        let port = media.internal_port;
        check_port_available(port).await?;

        std::fs::create_dir_all(output_dir)
            .with_context(|| format!("failed to create {}", output_dir.display()))?;

        tracing::info!(model = %model.name, binary = %binary.display(), "starting sd-server");
        let mut child = Command::new(binary)
            .args(&model.args)
            .args(["--listen-ip", "127.0.0.1", "--listen-port"])
            .arg(port.to_string())
            .arg("--no-media-view")
            .arg("--output-dir")
            .arg(output_dir)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("failed to start {}", binary.display()))?;
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(forward_sd_output(stdout));
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(forward_sd_output(stderr));
        }

        let process = SdProcess {
            child: Mutex::new(child),
            base_url: format!("http://127.0.0.1:{port}"),
            client: reqwest::Client::new(),
        };
        let ready = process
            .wait_until_ready(Duration::from_secs(media.startup_timeout_secs))
            .await;
        if let Err(error) = ready {
            // llama-server is started next and needs the memory this one holds.
            process.kill().await;
            return Err(error);
        }
        Ok(process)
    }

    async fn wait_until_ready(&self, timeout: Duration) -> Result<()> {
        let started = Instant::now();
        let url = format!("{}/v1/models", self.base_url);
        loop {
            if let Some(status) = self.child.lock().await.try_wait()? {
                bail!("sd-server exited during startup ({status}); see the log for its output");
            }
            let answer = self.client.get(&url).timeout(READY_CHECK * 4).send().await;
            if answer.is_ok_and(|r| r.status().is_success()) {
                tracing::info!(after = ?started.elapsed(), "sd-server is ready");
                return Ok(());
            }
            if started.elapsed() >= timeout {
                bail!("sd-server did not become ready within {timeout:?}");
            }
            tokio::time::sleep(READY_CHECK).await;
        }
    }

    /// Send an image generation request and return the answer.
    pub(crate) async fn generate(&self, body: &Value, timeout: Duration) -> Result<Value> {
        let request = self
            .client
            .post(format!("{}/v1/images/generations", self.base_url))
            .json(body);
        send(request, timeout).await
    }

    /// Send pictures to edit, with the prompt, size and count from `body`.
    pub(crate) async fn edit(
        &self,
        body: &Value,
        images: Vec<Bytes>,
        timeout: Duration,
    ) -> Result<Value> {
        let mut form = Form::new();
        for field in ["prompt", "size", "n"] {
            let value = match &body[field] {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            form = form.text(field, value);
        }
        for data in images {
            // `sd-server` takes a part for a file only if it has a file name.
            let length = data.len() as u64;
            let part = Part::stream_with_length(data, length).file_name("image");
            form = form.part("image[]", part);
        }
        let request = self
            .client
            .post(format!("{}/v1/images/edits", self.base_url))
            .multipart(form);
        send(request, timeout).await
    }

    /// Edit starting from a picture; `body` is for the `img2img` route.
    pub(crate) async fn edit_from_picture(&self, body: &Value, timeout: Duration) -> Result<Value> {
        let request = self
            .client
            .post(format!("{}/sdapi/v1/img2img", self.base_url))
            .json(body);
        let answer = send(request, timeout).await?;
        let created = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        Ok(from_sdapi(&answer, created))
    }

    pub(crate) async fn is_alive(&self) -> bool {
        matches!(self.child.lock().await.try_wait(), Ok(None))
    }

    /// Stop the server and wait until it has gone, so that its memory is free.
    pub(crate) async fn kill(&self) {
        match self.child.lock().await.kill().await {
            Ok(()) => tracing::info!("sd-server stopped"),
            Err(error) => tracing::warn!(%error, "failed to stop sd-server"),
        }
    }
}

/// Send a request to `sd-server` and return its answer.
async fn send(request: reqwest::RequestBuilder, timeout: Duration) -> Result<Value> {
    let response = request
        .timeout(timeout)
        .send()
        .await
        .context("request to sd-server failed")?;
    let status = response.status();
    let answer: Value = response
        .json()
        .await
        .context("sd-server sent an unreadable answer")?;
    if !status.is_success() {
        bail!("sd-server answered {status}: {answer}");
    }
    Ok(answer)
}
