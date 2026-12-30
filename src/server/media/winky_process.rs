//! WinkyUpscaler 2, a small upscaler that runs on the processor, through `scripts/media/winky.py`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use axum::body::Bytes;

use super::picture_program::PictureProgram;
use super::upscale::{Upscaler, WinkyVariant};
use super::upscale_process::ONE_AT_A_TIME;
use crate::config::WinkyConfig;

/// One of the two WinkyUpscaler 2 models.
#[derive(Debug, Clone)]
pub(crate) struct Winky {
    python: PathBuf,
    script: PathBuf,
    code_dir: PathBuf,
    variant: WinkyVariant,
    limit: Duration,
}

impl Winky {
    /// The upscaler the settings describe, if they are all set.
    pub(crate) fn from_config(config: &WinkyConfig, variant: WinkyVariant) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.script.clone(),
            code_dir: config.code_dir.clone()?,
            variant,
            limit: Duration::from_secs(config.timeout_secs),
        })
    }

    /// What the script is told: where the checkout and the two pictures are, and which model.
    fn arguments(&self, code_dir: &Path, input: &Path, output: &Path) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        for (flag, value) in [
            ("--code-dir", code_dir.as_os_str()),
            ("--input", input.as_os_str()),
            ("--output", output.as_os_str()),
        ] {
            args.extend([flag.into(), value.into()]);
        }
        args.extend(["--model".into(), self.variant.name().into()]);
        args
    }
}

impl Upscaler for Winky {
    /// Always four times the size, whatever `scale` is.
    async fn upscale(&self, png: Bytes, _scale: u32) -> Result<Bytes> {
        // Shared with Real-ESRGAN: two of them on the processor at once only slow each other.
        let _turn = ONE_AT_A_TIME.acquire().await?;
        let program = PictureProgram {
            python: &self.python,
            script: &self.script,
            what: "Winky upscaler",
            folder_prefix: "inferix-upscale-",
            limit: self.limit,
        };
        // Named from the server's folder, because the program starts in the run's.
        let code_dir = std::path::absolute(&self.code_dir)?;
        program
            .run(&png, |input, output| {
                Ok(self.arguments(&code_dir, input, output))
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> WinkyConfig {
        WinkyConfig {
            python: Some("python".into()),
            code_dir: Some("winky".into()),
            ..WinkyConfig::default()
        }
    }

    fn after(args: &[OsString], flag: &str) -> String {
        let at = args.iter().position(|a| a == flag).expect("flag is there");
        args[at + 1].to_string_lossy().into_owned()
    }

    #[test]
    fn the_script_is_told_the_checkout_the_pictures_and_the_model() {
        for (variant, name) in [
            (WinkyVariant::Fast, "fast"),
            (WinkyVariant::Detailed, "detailed"),
        ] {
            let winky = Winky::from_config(&config(), variant).expect("all set");
            let args = winky.arguments(Path::new("w"), Path::new("in.png"), Path::new("out.png"));

            assert_eq!(after(&args, "--code-dir"), "w");
            assert_eq!(after(&args, "--input"), "in.png");
            assert_eq!(after(&args, "--output"), "out.png");
            assert_eq!(after(&args, "--model"), name);
        }
    }

    #[test]
    fn without_all_the_settings_there_is_no_upscaler() {
        let config = WinkyConfig {
            code_dir: None,
            ..config()
        };
        assert!(Winky::from_config(&config, WinkyVariant::Fast).is_none());
    }
}
