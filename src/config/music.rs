//! `[media.music]`: music, with ACE-Step 1.5 (`[media.music.ace]`) and MusicGen
//! (`[media.music.musicgen]`). Stable Audio Open is offered for music too, where
//! `[media.sfx]` sets it up.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Music generation. Each model can be set up without the others.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicConfig {
    /// ACE-Step 1.5, in its XL and standard sizes.
    pub ace: AceConfig,
    /// MusicGen, whose weights are for non-commercial use only.
    pub musicgen: MusicGenConfig,
}

/// ACE-Step 1.5 through `ace-lm` and `ace-synth` from acestep.cpp, each run once for a track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AceConfig {
    /// Full path of the folder with `ace-lm` and `ace-synth`. Unset turns ACE-Step off.
    pub bin_dir: Option<PathBuf>,
    /// Full path of the folder with the GGUF weights.
    pub model_dir: Option<PathBuf>,
    /// The device the programs run on, as acestep.cpp names it.
    pub device: String,
    /// File name of the model that composes.
    pub lm: String,
    /// File name of the XL model that renders. It is offered if the file is there.
    pub xl: String,
    /// File name of the standard model that renders. It is offered if the file is there.
    pub standard: String,
    /// Longest wait for each of the two programs.
    pub timeout_secs: u64,
}

impl Default for AceConfig {
    fn default() -> Self {
        Self {
            bin_dir: None,
            model_dir: None,
            device: "CUDA0".into(),
            lm: "acestep-5Hz-lm-4B-Q8_0.gguf".into(),
            xl: "acestep-v15-xl-turbo-Q8_0.gguf".into(),
            standard: "acestep-v15-turbo-Q8_0.gguf".into(),
            timeout_secs: 600,
        }
    }
}

impl AceConfig {
    /// Is `file` among the weights, with programs to run it?
    pub fn has(&self, file: &str) -> bool {
        match (&self.bin_dir, &self.model_dir) {
            (Some(_), Some(weights)) => weights.join(file).is_file(),
            _ => false,
        }
    }
}

/// MusicGen through a Python script, run once for each track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicGenConfig {
    /// The Python that has `torch`, `transformers` and `soundfile`. Unset turns MusicGen off.
    pub python: Option<PathBuf>,
    /// Folder of a MusicGen model, in the `transformers` layout.
    pub model_dir: Option<PathBuf>,
    /// The script that runs it.
    pub script: PathBuf,
    /// Longest wait for one track.
    pub timeout_secs: u64,
}

impl Default for MusicGenConfig {
    fn default() -> Self {
        Self {
            python: None,
            model_dir: None,
            script: PathBuf::from("scripts/media/musicgen.py"),
            timeout_secs: 300,
        }
    }
}

impl MusicGenConfig {
    /// Is there a Python to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.model_dir.is_some()
    }
}
