//! `[media.upscale]`: larger pictures, with Real-ESRGAN through `sd-cli`, and with Kandinsky
//! ImageSR through its own Python program (`[media.upscale.kandinsky]`).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Upscaling: `sd-cli`, run once for each picture.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UpscaleConfig {
    /// The `sd-cli` program of stable-diffusion.cpp. Unset turns upscaling off.
    pub sd_cli_path: Option<PathBuf>,
    /// A 4x ESRGAN model, such as `RealESRGAN_x4plus_anime_6B.pth`.
    pub model: Option<PathBuf>,
    /// Longest wait for one picture. On the processor a megapixel takes minutes.
    pub timeout_secs: u64,
    /// Kandinsky ImageSR 2.0 (`[media.upscale.kandinsky]`).
    pub kandinsky: KandinskyConfig,
}

impl Default for UpscaleConfig {
    fn default() -> Self {
        Self {
            sd_cli_path: None,
            model: None,
            timeout_secs: 600,
            kandinsky: KandinskyConfig::default(),
        }
    }
}

impl UpscaleConfig {
    /// Is there a program to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.sd_cli_path.is_some() && self.model.is_some()
    }
}

/// Kandinsky ImageSR 2.0, run once for each picture, on the GPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KandinskyConfig {
    /// The Python that has CUDA PyTorch and `kandinsky-image-sr`. Unset turns it off.
    pub python: Option<PathBuf>,
    /// Full path of the checkout of kandinsky-image-sr, which has `scripts/run_inference.py`.
    pub code_dir: Option<PathBuf>,
    /// Full path of the folder with the bf16 weights (`model_index.json`, `transformer`, `vae`).
    pub model_dir: Option<PathBuf>,
    /// Longest wait for one picture.
    pub timeout_secs: u64,
}

impl Default for KandinskyConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            model_dir: None,
            timeout_secs: 600,
        }
    }
}

impl KandinskyConfig {
    /// Is there a Python to run, the program for it and the weights?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.model_dir.is_some()
    }
}
