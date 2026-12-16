//! `[media.similarity]`: how alike pictures look, measured with DINOv3 on the CPU.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Picture similarity: a small Python script, run once for each request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SimilarityConfig {
    /// The Python that has `onnxruntime`, `numpy` and `pillow`. Unset turns it off.
    pub python: Option<PathBuf>,
    /// The DINOv3 model, an `.onnx` file.
    pub model: Option<PathBuf>,
    /// What replies and `/v1/media/models` call the model.
    pub name: String,
    /// The script that does the work.
    pub script: PathBuf,
    /// Longest wait for one request.
    pub timeout_secs: u64,
}

impl Default for SimilarityConfig {
    fn default() -> Self {
        Self {
            python: None,
            model: None,
            name: "dinov3-vits16".into(),
            script: PathBuf::from("scripts/media/similarity.py"),
            timeout_secs: 120,
        }
    }
}

impl SimilarityConfig {
    /// Is there a Python to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.model.is_some()
    }
}
