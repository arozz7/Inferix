//! `[media.lora]`: style LoRAs a request may ask for by name.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The LoRAs on offer. A request names one of `styles`; it never names a file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LoraConfig {
    /// The folder the LoRA files are in. Unset turns LoRAs off.
    pub dir: Option<PathBuf>,
    /// The LoRAs on offer (`[[media.lora.styles]]`).
    pub styles: Vec<LoraStyle>,
}

/// One LoRA.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoraStyle {
    /// What a request calls it.
    pub name: String,
    /// Its file in `dir`, in the layer names `sd-server` reads.
    pub file: String,
    /// The image models it was trained for.
    pub models: Vec<String>,
    /// The multiplier that a request's `strength` of 1 means.
    #[serde(default = "full")]
    pub strength: f32,
}

fn full() -> f32 {
    1.0
}
