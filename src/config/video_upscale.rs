//! `[media.video_upscale]`: sharper, larger video clips, with SeedVR2 through its own Python
//! program, on the GPU.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// SeedVR2, run once for each clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoUpscaleConfig {
    /// The Python that has PyTorch with CUDA and the requirements of SeedVR2. Unset turns
    /// video upscaling off.
    pub python: Option<PathBuf>,
    /// Full path of the folder with `inference_cli.py`, a checkout of
    /// ComfyUI-SeedVR2_VideoUpscaler.
    pub code_dir: Option<PathBuf>,
    /// Full path of the folder with the weights: the models and `ema_vae_fp16.safetensors`.
    pub model_dir: Option<PathBuf>,
    /// File name of the 3B model. It is offered if the file is there.
    pub model_3b: String,
    /// File name of the 7B model. It is offered if the file is there.
    pub model_7b: String,
    /// Longest wait for one clip.
    pub timeout_secs: u64,
}

impl Default for VideoUpscaleConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            model_dir: None,
            model_3b: "seedvr2_ema_3b-Q4_K_M.gguf".into(),
            model_7b: "seedvr2_ema_7b-Q4_K_M.gguf".into(),
            timeout_secs: 3600,
        }
    }
}

impl VideoUpscaleConfig {
    /// Is there a Python to run, the program for it and a place for the weights?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.model_dir.is_some()
    }

    /// Is the weights file `name` in `model_dir`?
    pub fn has(&self, name: &str) -> bool {
        self.model_dir
            .as_deref()
            .is_some_and(|dir| Path::new(dir).join(name).is_file())
    }
}
