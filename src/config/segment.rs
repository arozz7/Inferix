//! `[media.segment]`: the SAM 3 worker that selects things in a picture by name, box or click.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The name of the segmentation model in `/v1/media/models`.
pub const SEGMENT_MODEL: &str = "sam3";

/// A Python worker that keeps SAM 3 loaded and answers over HTTP on this machine, borrowing
/// the GPU as the image models do.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SegmentConfig {
    /// The Python that has `torch`, `transformers` (with SAM 3) and `pillow`. Unset turns
    /// segmentation off.
    pub python: Option<PathBuf>,
    /// The folder of the SAM 3 model, in the Hugging Face layout.
    pub weights: Option<PathBuf>,
    /// The worker script.
    pub worker: PathBuf,
    /// Port the worker listens on, on this machine only.
    pub internal_port: u16,
    /// Longest wait for the worker to load the model (the first read of 3.4 GB took a minute).
    pub startup_timeout_secs: u64,
    /// Longest wait for one request.
    pub request_timeout_secs: u64,
    /// The most instances one name may return.
    pub max_instances: u32,
    /// The score an instance needs to be returned, from 0 to 1.
    pub threshold: f64,
}

impl Default for SegmentConfig {
    fn default() -> Self {
        Self {
            python: None,
            weights: None,
            worker: PathBuf::from("scripts/media/segment_worker.py"),
            internal_port: 7436,
            startup_timeout_secs: 600,
            request_timeout_secs: 120,
            max_instances: 8,
            threshold: 0.5,
        }
    }
}

impl SegmentConfig {
    /// Whether segmentation is set up.
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.weights.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_until_a_python_and_the_weights_are_named() {
        assert!(!SegmentConfig::default().is_configured());
        let python_only = SegmentConfig {
            python: Some("python".into()),
            ..SegmentConfig::default()
        };
        assert!(!python_only.is_configured());
        let both = SegmentConfig {
            weights: Some("sam3".into()),
            ..python_only
        };
        assert!(both.is_configured());
    }

    #[test]
    fn the_settings_have_defaults_and_are_read_from_the_file() {
        let config: SegmentConfig = toml::from_str("python = \"py\"\nweights = \"w\"\n").unwrap();

        assert_eq!(config.internal_port, 7436);
        assert_eq!(config.max_instances, 8);
        assert_eq!(config.threshold, 0.5);
        assert_eq!(
            config.worker.to_string_lossy(),
            "scripts/media/segment_worker.py"
        );
        assert!(config.is_configured());
    }
}
