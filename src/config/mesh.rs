//! `[media.mesh]`: 3D models from a picture, with TripoSR.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Image to 3D: a Python script, run once for each model it makes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshConfig {
    /// The Python that has torch and TripoSR's requirements. Unset turns 3D off.
    pub python: Option<PathBuf>,
    /// A checkout of TripoSR.
    pub code_dir: Option<PathBuf>,
    /// Folder with `model.ckpt`, `config.yaml` and `dino-config.json`.
    pub model_dir: Option<PathBuf>,
    /// The script that does the work.
    pub script: PathBuf,
    /// Longest wait for one model.
    pub timeout_secs: u64,
}

impl Default for MeshConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            model_dir: None,
            script: PathBuf::from("scripts/media/image_to_3d.py"),
            timeout_secs: 300,
        }
    }
}

impl MeshConfig {
    /// Is there a Python to run, with the code and the model for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.model_dir.is_some()
    }
}
