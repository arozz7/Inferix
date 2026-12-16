//! `[media.upscale]`: larger pictures, with Real-ESRGAN through `sd-cli`.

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
}

impl Default for UpscaleConfig {
    fn default() -> Self {
        Self {
            sd_cli_path: None,
            model: None,
            timeout_secs: 600,
        }
    }
}

impl UpscaleConfig {
    /// Is there a program to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.sd_cli_path.is_some() && self.model.is_some()
    }
}
