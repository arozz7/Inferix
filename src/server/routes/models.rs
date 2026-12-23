//! GET /v1/models — list available models.
//!
//! Returns an OpenAI-compatible model list containing:
//! - All entries from the named `[[models]]` registry in config.
//! - Any additional GGUF files discovered under `models_dir` (de-duplicated by name).
//!
//! The currently-loaded model is annotated with `"active": true`. A registry entry is the
//! loaded model when its file is the loaded file: the config name is only a label, so it is
//! not compared.

use std::path::Path;

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::model::registry::ModelRegistry;
use crate::server::error::ApiError;
use crate::server::model_availability::unavailable_reason;
use crate::server::AppState;

/// Whether `path` is the file of the loaded model, whose name (`current`) is the file stem
/// of the loaded model path. Case is ignored, as for names elsewhere in this list.
fn is_loaded_file(path: &Path, current: &str) -> bool {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case(current))
}

/// `GET /v1/models`
pub async fn list_models(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let cfg = state.config_snapshot().await;
    let current = state.current_model_name().await;

    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut data: Vec<Value> = Vec::new();

    // 1. Named registry entries (highest priority — they have explicit settings).
    for def in &cfg.models {
        seen.insert(def.name.to_lowercase());
        let mut entry = json!({
            "id": def.name,
            "object": "model",
            "created": 0,
            "owned_by": "inferix",
            "active": is_loaded_file(&def.path, &current),
            "available": true,
        });
        if let Some(reason) = unavailable_reason(&state, def) {
            entry["available"] = json!(false);
            entry["unavailable_reason"] = json!(reason);
        }
        data.push(entry);
    }

    // 2. Filesystem scan — add any model not already in the registry.
    if let Ok(entries) = ModelRegistry::scan(&cfg.model.models_dir) {
        for entry in entries {
            if seen.insert(entry.name.to_lowercase()) {
                data.push(json!({
                    "id": entry.name,
                    "object": "model",
                    "created": 0,
                    "owned_by": "inferix",
                    "active": entry.name.to_lowercase() == current.to_lowercase(),
                    "available": true,
                }));
            }
        }
    }

    Ok(Json(json!({
        "object": "list",
        "data": data,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_active_when_its_file_is_the_loaded_file_whatever_it_is_called() {
        let path = Path::new("/models/Muse-Glimmer-1.5-30B-UD-Q4_K_XL.gguf");

        assert!(is_loaded_file(path, "Muse-Glimmer-1.5-30B-UD-Q4_K_XL"));
        assert!(is_loaded_file(path, "muse-glimmer-1.5-30b-ud-q4_k_xl"));
    }

    #[test]
    fn another_file_is_not_active() {
        let path = Path::new("/models/Qwen4-35B-A3B-UD-Q6_K-00001-of-00002.gguf");

        assert!(!is_loaded_file(path, "Muse-Glimmer-1.5-30B-UD-Q4_K_XL"));
        assert!(!is_loaded_file(path, "Qwen4-35B-A3B-UD-Q6_K"));
    }

    #[test]
    fn a_sharded_file_matches_the_loaded_first_shard() {
        let path = Path::new("/m/Qwen4-35B-A3B-UD-Q6_K-00001-of-00002.gguf");

        assert!(is_loaded_file(path, "Qwen4-35B-A3B-UD-Q6_K-00001-of-00002"));
    }
}
