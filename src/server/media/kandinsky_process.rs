//! Kandinsky ImageSR, which enlarges a picture with its own Python script.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use axum::body::Bytes;

use super::picture_program::PictureProgram;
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
        Self::with_weights(config, config.model_dir.as_ref()?, creativity)
    }

    /// The same with the smaller Flash weights.
    pub(crate) fn flash(config: &KandinskyConfig, creativity: u8) -> Option<Self> {
        Self::with_weights(config, config.flash_model_dir.as_ref()?, creativity)
    }

    fn with_weights(config: &KandinskyConfig, weights: &Path, creativity: u8) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.code_dir.as_ref()?.join("scripts/run_inference.py"),
            weights: weights.to_path_buf(),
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
}

impl Upscaler for Kandinsky {
    /// At `scale` times the size, which is 2 or 4.
    async fn upscale(&self, png: Bytes, scale: u32) -> Result<Bytes> {
        let program = PictureProgram {
            python: &self.python,
            script: &self.script,
            what: "Kandinsky upscaler",
            folder_prefix: "inferix-upscale-",
            limit: self.limit,
        };
        // Named from the server's folder, because the program starts in the run's.
        let weights = std::path::absolute(&self.weights)?;
        program
            .run(&png, |input, output| {
                Ok(self.arguments(&weights, input, output, scale))
            })
            .await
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
    fn flash_runs_the_same_program_on_its_own_weights() {
        let config = KandinskyConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            flash_model_dir: Some("flash".into()),
            ..KandinskyConfig::default()
        };
        let flash = Kandinsky::flash(&config, 4).expect("needs no full-size weights");
        assert_eq!(flash.weights, PathBuf::from("flash"));
        assert_eq!(flash.script, kandinsky(4).script);
        assert!(Kandinsky::from_config(&config, 4).is_none());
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
