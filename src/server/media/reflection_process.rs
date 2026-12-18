//! WindowSeat, which removes reflections with its own Python script.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use axum::body::Bytes;

use super::picture_program::PictureProgram;
use crate::config::ReflectionConfig;

/// WindowSeat on Qwen-Image-Edit-2509, through `scripts/media/reflection.py`.
#[derive(Debug, Clone)]
pub(crate) struct WindowSeat {
    python: PathBuf,
    script: PathBuf,
    code_dir: PathBuf,
    model_dir: PathBuf,
    gguf: String,
    limit: Duration,
}

impl WindowSeat {
    /// The program the settings describe, if they are all set.
    pub(crate) fn from_config(config: &ReflectionConfig) -> Option<Self> {
        Some(Self {
            python: config.python.clone()?,
            script: config.script.clone(),
            code_dir: config.code_dir.clone()?,
            model_dir: config.model_dir.clone()?,
            gguf: config.gguf.clone(),
            limit: Duration::from_secs(config.timeout_secs),
        })
    }

    /// What the script is told: where WindowSeat's code and the weights are, and the files.
    fn arguments(&self, input: &Path, output: &Path) -> Result<Vec<OsString>> {
        // Named from the server's folder, because the program starts in the run's.
        let code = std::path::absolute(&self.code_dir)?;
        let models = std::path::absolute(&self.model_dir)?;
        let mut args: Vec<OsString> = Vec::new();
        for (flag, value) in [
            ("--code-dir", code.as_os_str()),
            ("--model-dir", models.as_os_str()),
            ("--gguf", self.gguf.as_ref()),
            ("--input", input.as_os_str()),
            ("--output", output.as_os_str()),
        ] {
            args.extend([flag.into(), value.into()]);
        }
        Ok(args)
    }

    /// `png` without the reflections, as a PNG of the same size.
    pub(crate) async fn remove(&self, png: Bytes) -> Result<Bytes> {
        let program = PictureProgram {
            python: &self.python,
            script: &self.script,
            what: "reflection remover",
            folder_prefix: "inferix-reflection-",
            limit: self.limit,
        };
        program
            .run(&png, |input, output| self.arguments(input, output))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windowseat() -> WindowSeat {
        let config = ReflectionConfig {
            python: Some("python".into()),
            code_dir: Some("code".into()),
            model_dir: Some("weights".into()),
            ..ReflectionConfig::default()
        };
        WindowSeat::from_config(&config).expect("all set")
    }

    fn after(args: &[OsString], flag: &str) -> String {
        let at = args.iter().position(|a| a == flag).expect("flag is there");
        args[at + 1].to_string_lossy().into_owned()
    }

    #[test]
    fn the_script_is_told_the_code_the_weights_the_file_and_the_pictures() {
        let args = windowseat()
            .arguments(Path::new("in.png"), Path::new("out.png"))
            .unwrap();

        assert!(Path::new(&after(&args, "--code-dir")).ends_with("code"));
        assert!(Path::new(&after(&args, "--model-dir")).ends_with("weights"));
        assert_eq!(after(&args, "--gguf"), "Qwen-Image-Edit-2509-Q4_K_S.gguf");
        assert_eq!(after(&args, "--input"), "in.png");
        assert_eq!(after(&args, "--output"), "out.png");
    }

    #[test]
    fn the_script_is_the_one_in_the_repository_unless_set() {
        assert!(windowseat().script.ends_with("scripts/media/reflection.py"));
    }

    #[test]
    fn without_all_the_settings_there_is_no_program() {
        let config = ReflectionConfig {
            python: Some("python".into()),
            ..ReflectionConfig::default()
        };
        assert!(WindowSeat::from_config(&config).is_none());
    }
}
