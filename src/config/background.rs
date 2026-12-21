//! `[media.background]`: background removal, run on the CPU.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The model behind background removal, as `/v1/media/models` and the answers name it.
pub const BACKGROUND_MODEL: &str = "birefnet-lite";
/// Its licence.
pub const BACKGROUND_LICENSE: &str = "MIT";

/// Background removal: a small Python script, run once for each picture.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BackgroundConfig {
    /// The Python that has `onnxruntime`, `numpy` and `pillow`. Unset turns it off.
    pub python: Option<PathBuf>,
    /// The BiRefNet-lite model, an `.onnx` file.
    pub model: Option<PathBuf>,
    /// The script that does the work.
    pub script: PathBuf,
    /// Longest wait for one picture.
    pub timeout_secs: u64,
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        Self {
            python: None,
            model: None,
            script: PathBuf::from("scripts/media/cutout.py"),
            timeout_secs: 120,
        }
    }
}

impl BackgroundConfig {
    /// Is there a Python to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.model.is_some()
    }
}
