//! Runs the background-removal script once for a picture: the picture goes in on stdin and
//! the cut-out comes back on stdout.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Semaphore;

use super::cutout::Cutter;
use super::cutout_holes::close_holes;
use crate::config::BackgroundConfig;

/// A run uses several processor cores and a few gigabytes, so pictures take turns.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
/// Every PNG starts with this.
const PNG_MAGIC: &[u8] = b"\x89PNG";

/// BiRefNet, through Python and ONNX Runtime.
pub(crate) struct Rembg {
    python: PathBuf,
    script: PathBuf,
    model: PathBuf,
    limit: Duration,
}

impl Rembg {
    /// The cutter the settings describe, if a Python and a model are set.
    pub(crate) fn from_config(config: &BackgroundConfig) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.script.clone(),
            model: config.model.clone()?,
            limit: Duration::from_secs(config.timeout_secs),
        })
    }
}

impl Cutter for Rembg {
    async fn cut(&self, picture: Bytes) -> Result<Bytes> {
        let _turn = ONE_AT_A_TIME.acquire().await?;
        // Dropping the child, on a timeout or a client gone, stops the script.
        let mut child = Command::new(&self.python)
            .arg("-I")
            .arg(&self.script)
            .arg("--model")
            .arg(&self.model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .context("background removal did not start")?;
        let mut stdin = child.stdin.take().context("the script has no input")?;
        let source = picture.clone();
        let feed = tokio::spawn(async move {
            let written = stdin.write_all(&picture).await;
            drop(stdin);
            written
        });
        let finished = tokio::time::timeout(self.limit, child.wait_with_output()).await;
        let Ok(output) = finished else {
            feed.abort();
            bail!("background removal was not done within {:?}", self.limit);
        };
        let output = output.context("background removal did not finish")?;
        // A write error means the script stopped reading; its own message says why.
        let _ = feed.await;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            tracing::warn!(output = last.unwrap_or(""), "background removal failed");
            bail!(
                "background removal failed ({}); see the server log",
                output.status
            );
        }
        if !output.stdout.starts_with(PNG_MAGIC) {
            bail!("background removal did not return a PNG");
        }
        let cut = Bytes::from(output.stdout);
        tokio::task::spawn_blocking(move || close_holes(&source, cut)).await?
    }
}
