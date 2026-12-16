//! `[media.mesh]`: 3D models, with TRELLIS.2 (`[media.mesh.trellis]`) and TripoSR.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 3D generation. Each generator is a program run once for each model it makes, and either
/// can be set up without the other.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshConfig {
    /// The Python that has torch and TripoSR's requirements. Unset turns TripoSR off.
    pub python: Option<PathBuf>,
    /// A checkout of TripoSR.
    pub code_dir: Option<PathBuf>,
    /// Folder with TripoSR's `model.ckpt`, `config.yaml` and `dino-config.json`.
    pub model_dir: Option<PathBuf>,
    /// The script that runs TripoSR.
    pub script: PathBuf,
    /// Longest wait for one TripoSR model.
    pub timeout_secs: u64,
    /// TRELLIS.2, which is the default model where it is set up.
    pub trellis: TrellisConfig,
    /// Checking a finished model against its picture.
    pub check: CheckConfig,
}

impl Default for MeshConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            model_dir: None,
            script: PathBuf::from("scripts/media/image_to_3d.py"),
            timeout_secs: 300,
            trellis: TrellisConfig::default(),
            check: CheckConfig::default(),
        }
    }
}

impl MeshConfig {
    /// Is there a Python to run, with the code and the model for TripoSR?
    pub fn triposr_ready(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.model_dir.is_some()
    }

    /// Is any 3D generator set up?
    pub fn is_configured(&self) -> bool {
        self.triposr_ready() || self.trellis.is_configured()
    }
}

/// Checking a finished model against the picture it was made from. It runs where
/// `[media.similarity]` is set up, with that section's Python and model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CheckConfig {
    /// TRELLIS.2 models to make at most for a request that names neither `attempts` nor a seed.
    pub attempts: u32,
    /// A model that scores under this is made again, if attempts remain.
    pub min_match: f32,
    /// The script that renders and scores a model.
    pub script: PathBuf,
    /// Longest wait for one check.
    pub timeout_secs: u64,
}

impl Default for CheckConfig {
    fn default() -> Self {
        Self {
            attempts: 2,
            min_match: 0.72,
            script: PathBuf::from("scripts/media/check_3d.py"),
            timeout_secs: 180,
        }
    }
}

/// TRELLIS.2 through `trellis-cli` from trellis.cpp.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TrellisConfig {
    /// Full path of `trellis-cli`, version 0.9.1 or later. Unset turns TRELLIS.2 off.
    pub cli: Option<PathBuf>,
    /// Full path of the folder with the GGUF weights.
    pub model_dir: Option<PathBuf>,
    /// Geometry resolution: 512, or 1024, which needs far more time and memory.
    pub resolution: u32,
    /// Longest wait for one model.
    pub timeout_secs: u64,
}

impl Default for TrellisConfig {
    fn default() -> Self {
        Self {
            cli: None,
            model_dir: None,
            resolution: 512,
            timeout_secs: 900,
        }
    }
}

impl TrellisConfig {
    /// Is there a program to run, with weights for it?
    pub fn is_configured(&self) -> bool {
        self.cli.is_some() && self.model_dir.is_some()
    }
}
