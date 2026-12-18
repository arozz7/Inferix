//! `[media.reflection]`: removing reflections from photographs, with WindowSeat.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// WindowSeat, a Python script run once for each picture, on the GPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionConfig {
    /// The Python that has CUDA PyTorch, diffusers with GGUF support, peft and gguf. Unset
    /// turns it off.
    pub python: Option<PathBuf>,
    /// A checkout of windowseat-reflection-removal, which has `windowseat_inference.py`.
    pub code_dir: Option<PathBuf>,
    /// The folder with the GGUF file, `transformer/`, `vae/` and `lora/`.
    pub model_dir: Option<PathBuf>,
    /// File name of the quantised Qwen-Image-Edit-2509 transformer in `model_dir`.
    pub gguf: String,
    /// The script that does the work.
    pub script: PathBuf,
    /// Longest wait for one picture.
    pub timeout_secs: u64,
}

impl Default for ReflectionConfig {
    fn default() -> Self {
        Self {
            python: None,
            code_dir: None,
            model_dir: None,
            gguf: "Qwen-Image-Edit-2509-Q4_K_S.gguf".into(),
            script: PathBuf::from("scripts/media/reflection.py"),
            timeout_secs: 900,
        }
    }
}

impl ReflectionConfig {
    /// Is there a Python to run, the program for it and the weights?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.code_dir.is_some() && self.model_dir.is_some()
    }
}
