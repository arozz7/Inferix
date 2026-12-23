//! The profile file as Inferix reads it. Only the fields used to choose a model are
//! typed; the rest of the file is passed on to clients as it is.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

/// The file layout this build understands.
pub const SCHEMA: u32 = 1;

/// Why the profile file could not be used.
#[derive(Debug, Error)]
pub enum ProfileError {
    /// The file could not be read.
    #[error("cannot read the profile file: {0}")]
    Read(#[from] std::io::Error),
    /// The file is not valid JSON of the expected shape.
    #[error("the profile file is not valid: {0}")]
    Parse(#[from] serde_json::Error),
    /// The file was written by a different version of the tools.
    #[error("the profile file has schema {found}; this build reads schema {SCHEMA}")]
    Schema {
        /// The version in the file.
        found: u32,
    },
}

/// A model file the profile describes.
#[derive(Debug, Clone, Deserialize)]
pub struct ProfileFile {
    /// File name, without folders.
    pub name: String,
    /// Size in bytes when it was tested.
    pub size_bytes: u64,
}

/// Speed figures, all optional because a model may lack a sweep.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Speed {
    /// Reply tokens per second on a short prompt.
    pub reply_tps_short: Option<f64>,
    /// Seconds to load the model.
    pub load_s: Option<f64>,
}

/// One job's result. The verdict (good, weak, unsettled) is already folded into the
/// roles by the exporter, so only the effort is read here.
#[derive(Debug, Clone, Deserialize)]
pub struct JobResult {
    /// Median seconds for one attempt.
    pub median_s: Option<f64>,
}

/// Roles by how the jobs came out.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Roles {
    /// Every job of the role came out good.
    pub fit: Vec<String>,
    /// Some job came out weak or unsettled.
    pub not_fit: Vec<String>,
    /// Fit, but judged by automatic rule checks only.
    pub rules_only: Vec<String>,
}

/// Settings the model was tested with.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Settings {
    /// Context window tested.
    pub context_size: Option<u32>,
}

/// What the tests found about one model.
#[derive(Debug, Clone, Deserialize)]
pub struct ModelProfile {
    /// The model's name in the config.
    pub name: String,
    /// `current` or `untested`, as exported.
    pub status: String,
    /// The files that were tested.
    pub files: Vec<ProfileFile>,
    /// Speed figures.
    #[serde(default)]
    pub speed: Speed,
    /// Job results by job name.
    #[serde(default)]
    pub jobs: BTreeMap<String, JobResult>,
    /// Roles by fitness.
    pub roles: Roles,
    /// Tested settings.
    #[serde(default)]
    pub settings: Settings,
}

/// One place in a curated quality order.
#[derive(Debug, Clone, Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct QualityEntry {
    /// The model's name in the config.
    pub model: String,
    /// What the place rests on, in words.
    pub basis: String,
    /// Things to know before relying on it.
    #[serde(default)]
    pub caveats: Vec<String>,
}

/// The whole file, typed where it matters.
#[derive(Debug, Clone, Deserialize)]
pub struct Profiles {
    /// Task word to the role it needs.
    pub tasks: BTreeMap<String, String>,
    /// Job name to the role it supports.
    pub job_roles: BTreeMap<String, String>,
    /// One entry per model.
    pub models: Vec<ModelProfile>,
    /// Curated order, best first, per role and for `default`. Written by the exporter
    /// from the owner's quality notes; absent in older files.
    #[serde(default)]
    pub quality_order: BTreeMap<String, Vec<QualityEntry>>,
}

impl Profiles {
    /// The curated order for `role`, else the `default` order, else none.
    pub fn order_for(&self, role: &str) -> &[QualityEntry] {
        self.quality_order
            .get(role)
            .or_else(|| self.quality_order.get("default"))
            .map_or(&[], Vec::as_slice)
    }
}

/// Read the file: its raw JSON (served as it is) and the typed view (used to choose).
pub fn load(path: &Path) -> Result<(Value, Profiles), ProfileError> {
    parse(&std::fs::read_to_string(path)?)
}

/// Parse profile text. A schema other than [`SCHEMA`] is refused.
pub fn parse(text: &str) -> Result<(Value, Profiles), ProfileError> {
    let raw: Value = serde_json::from_str(text)?;
    let found = raw.get("schema").and_then(Value::as_u64).unwrap_or(0) as u32;
    if found != SCHEMA {
        return Err(ProfileError::Schema { found });
    }
    let typed = serde_json::from_value(raw.clone())?;
    Ok((raw, typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../docs/model-profiles.example.json");

    #[test]
    fn the_example_file_loads() {
        let (raw, profiles) = parse(EXAMPLE).unwrap();

        assert_eq!(profiles.models.len(), 2);
        assert_eq!(profiles.models[0].name, "Example-Big-30B");
        assert_eq!(profiles.tasks["code-review"], "code reviewer");
        assert_eq!(profiles.job_roles["review"], "code reviewer");
        assert!(raw["models"][0]["speed"]["depths"].is_array());
    }

    #[test]
    fn typed_fields_come_from_the_file() {
        let (_, profiles) = parse(EXAMPLE).unwrap();
        let big = &profiles.models[0];

        assert_eq!(big.speed.reply_tps_short, Some(31.1));
        assert_eq!(big.settings.context_size, Some(196_608));
        assert_eq!(big.jobs["planning"].median_s, Some(25.0));
        assert!(big.roles.fit.contains(&"code reviewer".to_string()));
        assert_eq!(big.roles.rules_only, vec!["story writer".to_string()]);
    }

    #[test]
    fn the_curated_order_is_read_and_a_role_without_one_uses_the_default() {
        let (_, profiles) = parse(EXAMPLE).unwrap();

        let sub_agent = profiles.order_for("fast sub-agent");
        assert_eq!(sub_agent[0].model, "Example-Small-2B");
        let coding = profiles.order_for("coding agent");
        assert_eq!(coding[0].model, "Example-Big-30B");
        assert_eq!(coding[1].caveats, vec!["Fast but weak".to_string()]);
    }

    #[test]
    fn a_file_without_an_order_has_none() {
        let text = EXAMPLE.replace("\"quality_order\"", "\"other\"");

        let (_, profiles) = parse(&text).unwrap();

        assert!(profiles.order_for("coding agent").is_empty());
    }

    #[test]
    fn another_schema_is_refused() {
        let text = EXAMPLE.replace("\"schema\": 1", "\"schema\": 2");

        let error = parse(&text).unwrap_err();

        assert!(
            matches!(error, ProfileError::Schema { found: 2 }),
            "{error}"
        );
    }

    #[test]
    fn text_that_is_not_json_is_refused() {
        assert!(matches!(parse("{ nope"), Err(ProfileError::Parse(_))));
        assert!(matches!(
            parse("{\"schema\": 1}"),
            Err(ProfileError::Parse(_))
        ));
    }
}
