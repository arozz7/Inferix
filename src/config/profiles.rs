//! `[profiles]`: the model profile file that Inferix serves to apps.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where the model profiles are read from.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilesConfig {
    /// The `model-profiles.json` written by `jobs export`. Unset turns the profile
    /// routes off (they answer `{"configured": false}`). A relative path is relative
    /// to the folder Inferix is started from. The file is read on every request, so a
    /// new export is picked up without a restart.
    pub file: Option<PathBuf>,
    /// The `capability-profiles.json` written by `capabilities export`: which model to
    /// use for each image, speech, music and other capability. Unset turns
    /// `GET /v1/capabilities` and the capability form of `GET /v1/recommend` off (they
    /// answer `{"configured": false}`). Read on every request, like `file`.
    pub capabilities_file: Option<PathBuf>,
}
