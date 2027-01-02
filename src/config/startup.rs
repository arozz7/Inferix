//! Which model Inferix starts with: the first of a preference list that can run.
//!
//! `[model] default_models` names `[[models]]` entries best first. An entry whose files
//! are missing (model, drafter, vision projector or the llama-server program) is skipped
//! with a reason, so one missing file does not leave the server without a model. Without
//! the list, startup uses `[model]` and `[backend]` as given.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{apply_definition, entry_problem, AppConfig};

/// A model that was passed over, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Skipped {
    /// The `[[models]]` name from the preference list.
    pub model: String,
    /// What was wrong, naming files but never folders.
    pub reason: String,
}

/// One model to try at startup, with the configuration it runs under.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// The `[[models]]` name, or the file name when no list is set.
    pub name: String,
    /// Startup configuration with this model applied.
    pub config: AppConfig,
}

/// The order in which startup tries models, and the entries already ruled out.
#[derive(Debug, Clone)]
pub struct StartupPlan {
    /// First name of the preference list; `None` when no list is set.
    pub wanted: Option<String>,
    /// Models whose files are all present, best first.
    pub candidates: Vec<Candidate>,
    /// Entries skipped before any launch.
    pub skipped: Vec<Skipped>,
}

/// What startup did, kept for `/health` and for the fallback header.
#[derive(Debug, Clone, Serialize)]
pub struct StartupReport {
    /// First name of the preference list; `None` when no list is set.
    pub wanted: Option<String>,
    /// The model that is running.
    pub loaded: String,
    /// Models passed over before it, best first.
    pub skipped: Vec<Skipped>,
    /// File of the loaded model, to tell whether it is still the one running.
    #[serde(skip)]
    pub loaded_path: PathBuf,
}

impl StartupReport {
    /// Whether the model that runs is not the first choice.
    pub fn fell_back(&self) -> bool {
        !self.skipped.is_empty()
    }

    /// The text of the `X-Inferix-Fallback` header, if startup fell back.
    pub fn header_value(&self) -> Option<String> {
        let wanted = self.wanted.as_deref()?;
        let reason = &self.skipped.first()?.reason;
        let text = format!("wanted={wanted}; using={}; reason={reason}", self.loaded);
        Some(
            text.chars()
                .filter(|c| c.is_ascii() && !c.is_control())
                .collect(),
        )
    }
}

/// The preference list: `default_models`, else `default_model` alone, else empty.
fn preference_list(config: &AppConfig) -> Vec<String> {
    if !config.model.default_models.is_empty() {
        return config.model.default_models.clone();
    }
    config.model.default_model.iter().cloned().collect()
}

/// Names the first file `config` needs that is not on disk, or `None` when all are there.
pub fn missing_file(config: &AppConfig) -> Option<String> {
    let binary = &config.backend.binary_path;
    // A bare program name is looked up on PATH, not on disk.
    if binary.components().count() > 1 && !binary.exists() {
        return Some(format!(
            "llama-server program {} not found",
            file_name(binary)
        ));
    }
    if let Some(shard) = missing_shard(&config.model.model_path) {
        return Some(format!("model file {shard} not found"));
    }
    if let Some(drafter) = config.backend.draft_model.as_deref() {
        if !drafter.exists() {
            return Some(format!("drafter file {} not found", file_name(drafter)));
        }
    }
    if let Some(projector) = config.model.mmproj_path.as_deref() {
        if !projector.exists() {
            return Some(format!("projector file {} not found", file_name(projector)));
        }
    }
    None
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| "?".into(), |n| n.to_string_lossy().into_owned())
}

/// The first model file or shard of a split model (`-00001-of-00003`) that is missing.
fn missing_shard(path: &Path) -> Option<String> {
    if !path.exists() {
        return Some(file_name(path));
    }
    let name = file_name(path);
    let stem = name.strip_suffix(".gguf")?;
    let (head, total) = stem.rsplit_once("-of-")?;
    let (prefix, _first) = head.rsplit_once('-')?;
    let count: u32 = total.parse().ok()?;
    (1..=count)
        .map(|n| format!("{prefix}-{n:0width$}-of-{total}.gguf", width = total.len()))
        .find(|shard| !path.with_file_name(shard).exists())
}

/// Decide the order of startup attempts from the configuration.
pub fn plan(base: &AppConfig) -> StartupPlan {
    let names = preference_list(base);
    if names.is_empty() {
        let name = base.model.model_path.file_stem().map_or_else(
            || "local-model".into(),
            |s| s.to_string_lossy().into_owned(),
        );
        return StartupPlan {
            wanted: None,
            candidates: vec![Candidate {
                name,
                config: base.clone(),
            }],
            skipped: vec![],
        };
    }
    let (mut candidates, mut skipped) = (Vec::new(), Vec::new());
    for name in &names {
        let Some(def) = base
            .models
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(name))
        else {
            skipped.push(Skipped {
                model: name.clone(),
                reason: "not listed in [[models]]".into(),
            });
            continue;
        };
        let config = apply_definition(base, def);
        match entry_problem(base, def) {
            Some(reason) => skipped.push(Skipped {
                model: name.clone(),
                reason,
            }),
            None => candidates.push(Candidate {
                name: def.name.clone(),
                config,
            }),
        }
    }
    StartupPlan {
        wanted: names.first().cloned(),
        candidates,
        skipped,
    }
}
