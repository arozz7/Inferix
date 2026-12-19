//! `[media.voice_design]`: voices made from a description, and lines spoken in them, with
//! Qwen3-TTS.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Qwen3-TTS, a Python script run once for each line, on the GPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceDesignConfig {
    /// The Python that has CUDA PyTorch and `qwen-tts`. Unset turns it off.
    pub python: Option<PathBuf>,
    /// The folder with `voicedesign-1.7b` and `base-1.7b`, the two models' files.
    pub model_dir: Option<PathBuf>,
    /// The script that does the work.
    pub script: PathBuf,
    /// Longest wait for one line.
    pub timeout_secs: u64,
}

impl Default for VoiceDesignConfig {
    fn default() -> Self {
        Self {
            python: None,
            model_dir: None,
            script: PathBuf::from("scripts/media/qwen_tts.py"),
            timeout_secs: 900,
        }
    }
}

impl VoiceDesignConfig {
    /// Is there a Python to run and the models for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.model_dir.is_some()
    }
}
