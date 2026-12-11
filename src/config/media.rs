//! `[media]`: image models served by `sd-server`, which borrows the GPU from llama-server.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Settings for image generation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaConfig {
    /// The `sd-server` program of stable-diffusion.cpp. Unset turns image generation off.
    pub sd_server_path: Option<PathBuf>,
    /// Port `sd-server` listens on, on this machine only.
    pub internal_port: u16,
    /// Seconds without an image job before a chat request may take the GPU back.
    pub quiet_period_secs: u64,
    /// Longest wait for `sd-server` to start.
    pub startup_timeout_secs: u64,
    /// Longest wait for one image job. The first job on a model includes reading it.
    pub request_timeout_secs: u64,
    /// The image models (`[[media.models]]`). The first is used when a request names none.
    pub models: Vec<MediaModel>,
}

/// One image model.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaModel {
    /// The name clients send as `model`.
    pub name: String,
    /// `sd-server` arguments that load the model and set its defaults.
    #[serde(default)]
    pub args: Vec<String>,
    /// Pass `guidance_scale` and `negative_prompt` on. Leave off for distilled models,
    /// which run at a guidance of 1 and are spoiled by any other.
    #[serde(default)]
    pub accepts_guidance: bool,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            sd_server_path: None,
            internal_port: 7434,
            quiet_period_secs: 60,
            startup_timeout_secs: 600,
            request_timeout_secs: 900,
            models: Vec::new(),
        }
    }
}

impl MediaConfig {
    /// Is there a program to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.sd_server_path.is_some() && !self.models.is_empty()
    }

    /// The model called `name`, or the first one when no name is given.
    pub fn find(&self, name: Option<&str>) -> Option<&MediaModel> {
        match name {
            Some(name) => self.models.iter().find(|model| model.name == name),
            None => self.models.first(),
        }
    }
}
