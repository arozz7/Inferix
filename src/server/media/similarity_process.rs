//! Runs the similarity script once for a request. The pictures go into a folder of their
//! own, which is removed afterwards, and the scores come back on stdout.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::process::Command;
use tokio::sync::Semaphore;

use super::similarity::{read_scores, Scorer, SimilarityJob};
use crate::config::SimilarityConfig;

/// A run uses several processor cores, so requests take turns.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);

/// DINOv3, through Python and ONNX Runtime.
pub(crate) struct Dino {
    python: PathBuf,
    script: PathBuf,
    model: PathBuf,
    limit: Duration,
}

impl Dino {
    /// The scorer the settings describe, if a Python and a model are set.
    pub(crate) fn from_config(config: &SimilarityConfig) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.script.clone(),
            model: config.model.clone()?,
            limit: Duration::from_secs(config.timeout_secs),
        })
    }

    async fn run_in(&self, folder: &Path, job: &SimilarityJob) -> Result<Vec<f32>> {
        let mut command = Command::new(&self.python);
        command
            .arg("-I")
            .arg(&self.script)
            .arg("--model")
            .arg(&self.model);
        // The script reads each format from the content, so the names need no extension.
        let reference = folder.join("reference");
        tokio::fs::write(&reference, &job.reference).await?;
        command.arg(reference);
        for (index, picture) in job.candidates.iter().enumerate() {
            let path = folder.join(format!("candidate-{index}"));
            tokio::fs::write(&path, picture).await?;
            command.arg(path);
        }
        // Dropping the future, on a timeout, stops the script.
        command.stdin(Stdio::null()).kill_on_drop(true);
        let Ok(finished) = tokio::time::timeout(self.limit, command.output()).await else {
            bail!("the pictures were not compared within {:?}", self.limit);
        };
        let finished = finished.context("the similarity script did not start")?;
        if !finished.status.success() {
            let said = String::from_utf8_lossy(&finished.stderr);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            tracing::warn!(output = last.unwrap_or(""), "picture similarity failed");
            bail!(
                "the pictures could not be compared ({}); see the server log",
                finished.status
            );
        }
        read_scores(&finished.stdout, job.candidates.len())
    }
}

impl Scorer for Dino {
    async fn score(&self, job: &SimilarityJob) -> Result<Vec<f32>> {
        let _turn = ONE_AT_A_TIME.acquire().await?;
        let folder =
            std::env::temp_dir().join(format!("inferix-similarity-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, job).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, "could not remove the similarity request's folder");
        }
        result
    }
}
