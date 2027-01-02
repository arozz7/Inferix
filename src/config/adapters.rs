//! Add-on (LoRA) entries: `[[models]]` entries that name a `base` entry and an
//! `adapter` file. The base and its add-ons run as one loaded model; each request
//! says which add-on is applied, so asking for another one needs no reload.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{apply_definition, missing_file, AppConfig, ModelDefinition};

/// An add-on loaded beside a model, switched on by asking for `name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Adapter {
    /// The `[[models]]` name that turns it on.
    pub name: String,
    /// The GGUF add-on file.
    pub path: PathBuf,
    /// How strongly it is applied when on.
    #[serde(default = "full_strength")]
    pub scale: f64,
}

fn full_strength() -> f64 {
    1.0
}

/// The entry whose settings `def` runs with: its base, or `def` itself.
pub(super) fn settings_entry<'a>(
    config: &'a AppConfig,
    def: &'a ModelDefinition,
) -> &'a ModelDefinition {
    def.base
        .as_deref()
        .and_then(|name| find_base(config, name))
        .unwrap_or(def)
}

/// The add-ons of `entry`, in the order of the configuration. A file that is not on
/// disk is left out, so that the base still runs without it.
pub(super) fn adapters_of(config: &AppConfig, entry: &ModelDefinition) -> Vec<Adapter> {
    config
        .models
        .iter()
        .filter(|add_on| {
            add_on
                .base
                .as_deref()
                .is_some_and(|base| base.eq_ignore_ascii_case(&entry.name))
        })
        .filter(|add_on| add_on_problem(config, add_on).is_none())
        .filter_map(|add_on| {
            Some(Adapter {
                name: add_on.name.clone(),
                path: add_on.adapter.clone()?,
                scale: add_on.adapter_scale.unwrap_or_else(full_strength),
            })
        })
        .collect()
}

/// Why `def` cannot run, or `None` when it can.
pub fn entry_problem(config: &AppConfig, def: &ModelDefinition) -> Option<String> {
    add_on_problem(config, def).or_else(|| missing_file(&apply_definition(config, def)))
}

fn find_base<'a>(config: &'a AppConfig, name: &str) -> Option<&'a ModelDefinition> {
    config
        .models
        .iter()
        .find(|entry| entry.base.is_none() && entry.name.eq_ignore_ascii_case(name))
}

/// What is wrong with an add-on entry. `None` for a sound one and for any other entry.
fn add_on_problem(config: &AppConfig, def: &ModelDefinition) -> Option<String> {
    let name = def.base.as_deref()?;
    let Some(base) = find_base(config, name) else {
        return Some(format!(
            "its base '{name}' is not a [[models]] entry without a base"
        ));
    };
    let Some(adapter) = def.adapter.as_deref() else {
        return Some("it names a base but no adapter file".into());
    };
    if !adapter.exists() {
        let file = adapter.file_name().unwrap_or(adapter.as_os_str());
        return Some(format!("adapter file {} not found", file.to_string_lossy()));
    }
    if def
        .adapter_scale
        .is_some_and(|scale| !scale.is_finite() || scale <= 0.0)
    {
        return Some("its adapter_scale must be a number above 0".into());
    }
    if def.path != base.path {
        return Some("its path is not the base's path".into());
    }
    has_own_settings(def)
        .then(|| "it takes its settings from its base; remove the other settings".into())
}

fn has_own_settings(def: &ModelDefinition) -> bool {
    let expected = ModelDefinition {
        name: def.name.clone(),
        path: def.path.clone(),
        base: def.base.clone(),
        adapter: def.adapter.clone(),
        adapter_scale: def.adapter_scale,
        ..ModelDefinition::default()
    };
    serde_json::to_value(def).ok() != serde_json::to_value(expected).ok()
}
