//! `[media.upscale]`: larger pictures, with Real-ESRGAN through `sd-cli`, and with Kandinsky
//! ImageSR through its own Python program (`[media.upscale.kandinsky]`), and with
//! WinkyUpscaler 2 on the processor (`[media.upscale.winky]`).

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
    /// WinkyUpscaler 2 (`[media.upscale.winky]`).
    pub winky: WinkyConfig,
}

impl Default for UpscaleConfig {
    fn default() -> Self {
        Self {
            sd_cli_path: None,
            model: None,
            timeout_secs: 600,
            kandinsky: KandinskyConfig::default(),
            winky: WinkyConfig::default(),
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
    /// Full path of the folder with the ImageSR 2.0 Flash weights, laid out the same way. Set,
    /// it offers `kandinsky-imagesr-flash` as well.
    pub flash_model_dir: Option<PathBuf>,
    /// Longest wait for one picture.
    pub timeout_secs: u64,
}

impl Default for KandinskyConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            model_dir: None,
            flash_model_dir: None,
            timeout_secs: 600,
        }
    }
}

impl KandinskyConfig {
    /// Is there a Python to run, the program for it and the weights?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.model_dir.is_some()
    }

    /// The same for the Flash weights, which need not have the others beside them.
    pub fn flash_is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.flash_model_dir.is_some()
    }
}

/// WinkyUpscaler 2, run once for each picture, on the processor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WinkyConfig {
    /// A Python with PyTorch (the CPU build is enough), `safetensors`, `numpy` and `pillow`.
    /// Unset turns it off.
    pub python: Option<PathBuf>,
    /// A checkout of WinkyUpscaler-2, which has `upscale.py`, `winkynet.py` and `weights`.
    pub code_dir: Option<PathBuf>,
    /// The Inferix program that runs it.
    pub script: PathBuf,
    /// Longest wait for one picture.
    pub timeout_secs: u64,
}

impl Default for WinkyConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            script: PathBuf::from("scripts/media/winky.py"),
            timeout_secs: 600,
        }
    }
}

impl WinkyConfig {
    /// Is there a Python to run and a checkout for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some()
    }
}
