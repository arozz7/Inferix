//! A managed `sd-server` child process, serving one image model.

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use base64::Engine;
use reqwest::multipart::{Form, Part};
use serde_json::{json, Value};
use tokio::process::Command;

use super::child_server::ChildServer;
use crate::config::{MediaConfig, MediaModel};
use crate::server::media::images::from_sdapi;
use crate::server::media::tileable::{self, Painter};
use crate::server::media::video_wire::job_id;

/// The command that runs `sd-server` for one model, on loopback only.
///
/// `--disable-image-metadata` keeps the prompt and the model file paths out of the pictures
/// (and videos) it writes.
pub(super) fn sd_server_command(
    binary: &Path,
    model_args: &[String],
    port: u16,
    output_dir: &Path,
) -> Command {
    let mut command = Command::new(binary);
    command
        .args(model_args)
        .args(["--listen-ip", "127.0.0.1", "--listen-port"])
        .arg(port.to_string())
        .arg("--no-media-view")
        .arg("--disable-image-metadata")
        .arg("--output-dir")
        .arg(output_dir);
    command
}

/// Put the folder of `ffmpeg` first on the command's `PATH`: `sd-server` runs `ffmpeg` to
/// save a clip with sound. A bare program name is on the path already, or nowhere.
pub(super) fn add_to_path(command: &mut Command, ffmpeg: Option<&Path>, path: Option<OsString>) {
    let Some(folder) = ffmpeg
        .and_then(Path::parent)
        .filter(|folder| !folder.as_os_str().is_empty())
    else {
        return;
    };
    let rest = path.unwrap_or_default();
    let folders = std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&rest));
    match std::env::join_paths(folders) {
        Ok(joined) => {
            command.env("PATH", joined);
        }
        Err(error) => tracing::warn!(%error, "could not add ffmpeg to the PATH of sd-server"),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// The body for `sd-server`'s `txt2img` route, from the body for its OpenAI routes.
pub(super) fn txt2img_body(body: &Value, references: &[Bytes]) -> Value {
    let size = body["size"].as_str().and_then(|size| size.split_once('x'));
    let side = |text: &str| text.parse::<u32>().ok();
    let mut request = json!({
        "prompt": body["prompt"],
        "width": size.and_then(|(width, _)| side(width)),
        "height": size.and_then(|(_, height)| side(height)),
        "batch_size": body["n"],
        "lora": body["lora"],
    });
    if !references.is_empty() {
        let encoded: Vec<String> = references
            .iter()
            .map(|data| base64::engine::general_purpose::STANDARD.encode(data))
            .collect();
        request["extra_images"] = json!(encoded);
    }
    request
}

/// The image model, as the seam repairs see it. `timeout` is for each picture.
struct SdPainter<'a> {
    process: &'a SdProcess,
    timeout: Duration,
}

impl Painter for SdPainter<'_> {
    async fn generate(&self, body: &Value) -> Result<Value> {
        self.process.generate(body, self.timeout).await
    }

    async fn inpaint(&self, body: &Value) -> Result<Value> {
        self.process.edit_from_picture(body, self.timeout).await
    }
}

/// A running `sd-server`.
pub(crate) struct SdProcess {
    server: ChildServer,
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
        std::fs::create_dir_all(output_dir)
            .with_context(|| format!("failed to create {}", output_dir.display()))?;

        tracing::info!(model = %model.name, binary = %binary.display(), "starting sd-server");
        let mut command = sd_server_command(binary, &model.args, port, output_dir);
        if let Some(dir) = &media.lora.dir {
            command.arg("--lora-model-dir").arg(dir);
        }
        add_to_path(
            &mut command,
            media.ffmpeg_path.as_deref(),
            std::env::var_os("PATH"),
        );
        let timeout = Duration::from_secs(media.startup_timeout_secs);
        let server = ChildServer::start(command, "sd-server", port, "/v1/models", timeout).await?;
        Ok(SdProcess { server })
    }

    /// Send an image generation request and return the answer.
    pub(crate) async fn generate(&self, body: &Value, timeout: Duration) -> Result<Value> {
        if body.get("lora").is_some() {
            return self.txt2img(body, &[], timeout).await;
        }
        let request = self
            .server
            .client
            .post(self.server.url("/v1/images/generations"))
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
        if body.get("lora").is_some() {
            return self.txt2img(body, &images, timeout).await;
        }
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
            .server
            .client
            .post(self.server.url("/v1/images/edits"))
            .multipart(form);
        send(request, timeout).await
    }

    /// A generation, or an edit of `references`, through the route that takes a LoRA:
    /// `sd-server`'s OpenAI routes refuse one.
    async fn txt2img(
        &self,
        body: &Value,
        references: &[Bytes],
        timeout: Duration,
    ) -> Result<Value> {
        let request = self
            .server
            .client
            .post(self.server.url("/sdapi/v1/txt2img"))
            .json(&txt2img_body(body, references));
        let answer = send(request, timeout).await?;
        Ok(from_sdapi(&answer, now()))
    }

    /// Edit starting from a picture; `body` is for the `img2img` route.
    pub(crate) async fn edit_from_picture(&self, body: &Value, timeout: Duration) -> Result<Value> {
        let request = self
            .server
            .client
            .post(self.server.url("/sdapi/v1/img2img"))
            .json(body);
        let answer = send(request, timeout).await?;
        Ok(from_sdapi(&answer, now()))
    }

    /// Generate a picture that repeats without seams; `body` is for a generation.
    pub(crate) async fn generate_tileable(&self, body: &Value, timeout: Duration) -> Result<Value> {
        let painter = SdPainter {
            process: self,
            timeout,
        };
        tileable::make(&painter, body).await
    }

    /// Start a video job and return its id. `body` is from `video_wire::submit_body`.
    pub(crate) async fn submit_video(&self, body: &Value, timeout: Duration) -> Result<String> {
        let request = self
            .server
            .client
            .post(self.server.url("/sdcpp/v1/vid_gen"))
            .json(body);
        let answer = send(request, timeout).await?;
        match job_id(&answer) {
            Some(id) => Ok(id.to_string()),
            None => bail!("sd-server sent no usable job id"),
        }
    }

    /// The state of a video job, as `sd-server` reports it. It holds `generation_info`, so
    /// pass it through `video_wire::report` and never to a client.
    pub(crate) async fn video_job(&self, id: &str, timeout: Duration) -> Result<Value> {
        let request = self.server.client.get(self.job_url(id)?);
        send(request, timeout).await
    }

    /// Ask `sd-server` to stop a video job.
    pub(crate) async fn cancel_video(&self, id: &str, timeout: Duration) -> Result<()> {
        let url = format!("{}/cancel", self.job_url(id)?);
        send(self.server.client.post(url), timeout).await?;
        Ok(())
    }

    fn job_url(&self, id: &str) -> Result<String> {
        if job_id(&serde_json::json!({ "id": id })).is_none() {
            bail!("not a job id");
        }
        Ok(self.server.url(&format!("/sdcpp/v1/jobs/{id}")))
    }

    pub(crate) async fn is_alive(&self) -> bool {
        self.server.is_alive().await
    }

    /// Stop the server and wait until it has gone, so that its memory is free.
    pub(crate) async fn kill(&self) {
        self.server.kill().await;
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
