//! GET /v1/models/profiles and GET /v1/models/recommend: what the tests found about each
//! model, and which models suit a task. Read-only; the data comes from the file named
//! in `[profiles] file`, read on every request.

use std::path::{Path, PathBuf};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::images::error;
use crate::config::{apply_definition, missing_file, AppConfig, ModelDefinition};
use crate::server::profiles::recommend::{
    file_state, recommend, Candidate, ModelState, Query as Ask,
};
use crate::server::profiles::serve::{annotate, read_query, recommend_body};
use crate::server::profiles::{load, Profiles};
use crate::server::AppState;

/// Query of `GET /v1/models/profiles`.
#[derive(Debug, Deserialize)]
pub struct ProfilesParams {
    /// Only this model.
    model: Option<String>,
}

/// Query of `GET /v1/models/recommend`.
#[derive(Debug, Deserialize)]
pub struct RecommendParams {
    pub(super) task: Option<String>,
    pub(super) context: Option<u32>,
    pub(super) max_load_s: Option<f64>,
    pub(super) prefer: Option<String>,
}

fn not_configured() -> Response {
    Json(json!({"configured": false})).into_response()
}

/// Read the file, or the reply that says why not.
async fn read(config: &AppConfig) -> Result<(Value, Profiles), Response> {
    let Some(path) = config.profiles.file.clone() else {
        return Err(not_configured());
    };
    match tokio::task::spawn_blocking(move || load(&path)).await {
        Ok(Ok(profiles)) => Ok(profiles),
        Ok(Err(e)) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "profile_error",
            &e.to_string(),
        )),
        Err(e) => Err(error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "profile_error",
            &e.to_string(),
        )),
    }
}

/// Where a model's files can be: beside the model file, and beside its vision projector
/// (which may live in another folder, such as the parent of a quant's subfolder).
fn search_dirs(def: &ModelDefinition) -> Vec<PathBuf> {
    let beside = |path: &Path| {
        path.parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    };
    let mut dirs = vec![beside(&def.path)];
    if let Some(projector) = &def.mmproj_path {
        let dir = if projector.is_absolute() {
            beside(projector)
        } else {
            beside(&def.path).join(beside(projector))
        };
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// Each profile's state against the config and the files on disk, and whether it is loaded.
async fn states(
    state: &AppState,
    config: &AppConfig,
    profiles: &Profiles,
) -> Vec<(ModelState, bool)> {
    let current = state.current_model_name().await;
    profiles
        .models
        .iter()
        .map(|profile| {
            let Some(def) = config.models.iter().find(|d| d.name == profile.name) else {
                return (ModelState::NotInConfig, false);
            };
            let loaded = def.path.file_stem().and_then(|s| s.to_str()) == Some(current.as_str());
            if let Some(why) = missing_file(&apply_definition(&state.base_config, def)) {
                return (ModelState::Unavailable(why), loaded);
            }
            let dirs = search_dirs(def);
            let found = file_state(profile, |name| {
                dirs.iter()
                    .find_map(|dir| std::fs::metadata(dir.join(name)).ok())
                    .map(|m| m.len())
            });
            (found, loaded)
        })
        .collect()
}

/// `GET /v1/models/profiles`
pub async fn list(State(state): State<AppState>, Query(params): Query<ProfilesParams>) -> Response {
    let config = state.config_snapshot().await;
    let (mut raw, profiles) = match read(&state.base_config).await {
        Ok(found) => found,
        Err(reply) => return reply,
    };
    let computed = states(&state, &config, &profiles).await;
    if let Err(message) = annotate(&mut raw, &computed, params.model.as_deref()) {
        return error(StatusCode::NOT_FOUND, "not_found", &message);
    }
    raw["configured"] = json!(true);
    Json(raw).into_response()
}

/// `GET /v1/models/recommend`
pub async fn pick(
    State(state): State<AppState>,
    Query(params): Query<RecommendParams>,
) -> Response {
    let config = state.config_snapshot().await;
    let (raw, profiles) = match read(&state.base_config).await {
        Ok(found) => found,
        Err(reply) => return reply,
    };
    let (role, prefer) =
        match read_query(&profiles, params.task.as_deref(), params.prefer.as_deref()) {
            Ok(read) => read,
            Err(message) => {
                return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
            }
        };
    let computed = states(&state, &config, &profiles).await;
    let candidates: Vec<Candidate<'_>> = profiles
        .models
        .iter()
        .zip(&computed)
        .map(|(profile, (found, loaded))| Candidate {
            profile,
            state: found.clone(),
            loaded: *loaded,
        })
        .collect();
    let task = params.task.as_deref().unwrap_or_default();
    let order = profiles.order_for(&role);
    let ask = Ask {
        role: &role,
        context: params.context,
        max_load_s: params.max_load_s,
        prefer,
        order,
    };
    let (ranked, excluded) = recommend(&ask, &profiles, &candidates);
    let loaded = candidates
        .iter()
        .find(|c| c.loaded)
        .map(|c| c.profile.name.as_str());
    Json(recommend_body(
        task,
        &role,
        &raw["generated"],
        loaded,
        (prefer, order),
        &ranked,
        &excluded,
    ))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(path: &str, projector: Option<&str>) -> ModelDefinition {
        ModelDefinition {
            name: "m".into(),
            path: path.into(),
            mmproj_path: projector.map(PathBuf::from),
            ..ModelDefinition::default()
        }
    }

    #[test]
    fn files_are_looked_for_beside_the_model() {
        let dirs = search_dirs(&def("/models/q/UD-Q6_K/m-00001.gguf", None));

        assert_eq!(dirs, [PathBuf::from("/models/q/UD-Q6_K")]);
    }

    #[test]
    fn an_absolute_projector_adds_its_own_folder() {
        let dirs = search_dirs(&def(
            "/models/q/UD-Q6_K/m.gguf",
            Some("/models/q/mmproj.gguf"),
        ));

        assert_eq!(
            dirs,
            [
                PathBuf::from("/models/q/UD-Q6_K"),
                PathBuf::from("/models/q")
            ]
        );
    }

    #[test]
    fn a_relative_projector_is_relative_to_the_model_and_a_bare_name_adds_nothing() {
        let up = search_dirs(&def("/models/q/UD-Q6_K/m.gguf", Some("../mmproj.gguf")));
        let bare = search_dirs(&def("/models/q/m.gguf", Some("mmproj.gguf")));

        assert_eq!(up[1], PathBuf::from("/models/q/UD-Q6_K/.."));
        assert_eq!(bare, [PathBuf::from("/models/q")]);
    }
}
