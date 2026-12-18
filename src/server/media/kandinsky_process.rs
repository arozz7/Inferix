//! Runs Kandinsky ImageSR once to enlarge a picture. The program reads and writes files, so
//! each run gets a folder of its own, which is removed afterwards.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Bytes;

use super::child_run;
use super::upscale::Upscaler;
use crate::config::KandinskyConfig;

/// Kandinsky ImageSR 2.0, through its own inference script.
#[derive(Debug, Clone)]
pub(crate) struct Kandinsky {
    python: PathBuf,
    script: PathBuf,
    weights: PathBuf,
    creativity: u8,
    limit: Duration,
}

impl Kandinsky {
    /// The upscaler the settings describe, if they are all set.
    pub(crate) fn from_config(config: &KandinskyConfig, creativity: u8) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.code_dir.as_ref()?.join("scripts/run_inference.py"),
            weights: config.model_dir.clone()?,
            creativity,
            limit: Duration::from_secs(config.timeout_secs),
        })
    }

    /// What the script is told: where the weights, the picture and the answer are, and how
    /// much to enlarge and how freely.
    fn arguments(&self, weights: &Path, input: &Path, output: &Path, scale: u32) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        for (flag, value) in [
            ("--model", weights.as_os_str()),
            ("--input", input.as_os_str()),
            ("--output", output.as_os_str()),
        ] {
            args.extend([flag.into(), value.into()]);
        }
        args.extend([
            "--upscale-factor".into(),
            scale.to_string().into(),
            "--creativity".into(),
            self.creativity.to_string().into(),
        ]);
        args
    }

    async fn run_in(&self, folder: &Path, png: &[u8], scale: u32) -> Result<Bytes> {
        let (input, output) = (folder.join("in.png"), folder.join("out.png"));
        tokio::fs::write(&input, png).await?;
        // Named from the server's folder, because the program starts in the job's.
        let script = std::path::absolute(&self.script)?;
        let weights = std::path::absolute(&self.weights)?;
        let log = folder.join("output.log");
        let said = File::create(&log)?;
        let mut command = child_run::python(&self.python, folder);
        command
            .arg(script)
            .args(self.arguments(&weights, &input, &output, scale))
            .stdout(said.try_clone()?)
            .stderr(said);
        // Dropping the future, on a client gone, stops the program.
        let cancel = AtomicBool::new(false);
        child_run::finished(command, "Kandinsky upscaler", &log, self.limit, &cancel).await?;
        let picture = tokio::fs::read(&output)
            .await
            .context("Kandinsky wrote no picture")?;
        Ok(picture.into())
    }
}

impl Upscaler for Kandinsky {
    /// At `scale` times the size, which is 2 or 4.
    async fn upscale(&self, png: Bytes, scale: u32) -> Result<Bytes> {
        let folder = std::env::temp_dir().join(format!("inferix-upscale-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&folder).await?;
        let result = self.run_in(&folder, &png, scale).await;
        if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
            tracing::warn!(%error, "could not remove the upscaling folder");
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kandinsky(creativity: u8) -> Kandinsky {
        let config = KandinskyConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            model_dir: Some("weights".into()),
            ..KandinskyConfig::default()
        };
        Kandinsky::from_config(&config, creativity).expect("all set")
    }

    fn after(args: &[OsString], flag: &str) -> String {
        let at = args.iter().position(|a| a == flag).expect("flag is there");
        args[at + 1].to_string_lossy().into_owned()
    }

    #[test]
    fn the_script_is_told_the_picture_the_scale_and_the_creativity() {
        let args =
            kandinsky(6).arguments(Path::new("w"), Path::new("in.png"), Path::new("out.png"), 2);

        assert_eq!(after(&args, "--model"), "w");
        assert_eq!(after(&args, "--input"), "in.png");
        assert_eq!(after(&args, "--output"), "out.png");
        assert_eq!(after(&args, "--upscale-factor"), "2");
        assert_eq!(after(&args, "--creativity"), "6");
    }

    #[test]
    fn the_script_is_the_one_in_the_code_folder() {
        let script = kandinsky(4).script;
        assert!(script.ends_with("scripts/run_inference.py"));
    }

    #[test]
    fn without_all_the_settings_there_is_no_upscaler() {
        let config = KandinskyConfig {
            python: Some("python".into()),
            ..KandinskyConfig::default()
        };
        assert!(Kandinsky::from_config(&config, 4).is_none());
    }
}
