//! GET /v1/capabilities and GET /v1/recommend: what this server can do, and which model to
//! use for it, from measured results. Read-only; the data comes from the file named in
//! `[profiles] capabilities_file`, read on every request.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::images::error;
use super::profiles::{pick, RecommendParams};
use crate::config::{AppConfig, MediaConfig};
use crate::server::capabilities::select::{choose, Prefer, Query as Ask, TOP};
use crate::server::capabilities::types::Entry;
use crate::server::capabilities::{load, Capabilities};
use crate::server::AppState;

/// Query of `GET /v1/capabilities`.
#[derive(Debug, Deserialize)]
pub struct ListParams {
    /// Comma-separated licence categories to keep.
    licence: Option<String>,
    prefer: Option<String>,
}

/// Query of `GET /v1/recommend`.
#[derive(Debug, Deserialize)]
pub struct AskParams {
    /// A capability name such as `image.edit`.
    capability: Option<String>,
    licence: Option<String>,
    prefer: Option<String>,
    limit: Option<usize>,
    // The text form (`task=...`) is answered by the model profiles.
    task: Option<String>,
    context: Option<u32>,
    max_load_s: Option<f64>,
}

fn bad_request(message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, "invalid_request_error", message)
}

async fn read(config: &AppConfig) -> Result<Capabilities, Response> {
    let Some(path) = config.profiles.capabilities_file.clone() else {
        return Err(Json(json!({"configured": false})).into_response());
    };
    let failed =
        |message: String| error(StatusCode::INTERNAL_SERVER_ERROR, "profile_error", &message);
    match tokio::task::spawn_blocking(move || load(&path)).await {
        Ok(Ok(file)) => Ok(file),
        Ok(Err(e)) => Err(failed(e.to_string())),
        Err(e) => Err(failed(e.to_string())),
    }
}

/// Whether a model name is set up here. Image and video models come from
/// `[[media.models]]`; other families join as their results are added to the notes.
fn is_set_up(media: &MediaConfig, name: &str) -> bool {
    media.models.iter().any(|m| m.name == name)
}

fn read_prefer(prefer: Option<&str>) -> Result<Prefer, String> {
    match prefer.unwrap_or("quality") {
        "quality" => Ok(Prefer::Quality),
        "speed" => Ok(Prefer::Speed),
        other => Err(format!("prefer must be quality or speed, not {other:?}")),
    }
}

fn read_licences(text: Option<&str>) -> Option<Vec<String>> {
    text.map(|t| {
        t.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    })
}

fn answer(
    name: &str,
    entry: &Entry,
    media: &MediaConfig,
    licences: Option<&[String]>,
    prefer: Prefer,
    limit: usize,
) -> Value {
    let ask = Ask {
        licences,
        prefer,
        limit,
    };
    let (ranked, excluded) = choose(entry, &|model| is_set_up(media, model), &ask);
    json!({
        "capability": name,
        "description": entry.description,
        "ranked": ranked,
        "excluded": excluded,
    })
}

/// `GET /v1/capabilities`
pub async fn list(State(state): State<AppState>, Query(params): Query<ListParams>) -> Response {
    let config = state.config_snapshot().await;
    let file = match read(&state.base_config).await {
        Ok(file) => file,
        Err(reply) => return reply,
    };
    let prefer = match read_prefer(params.prefer.as_deref()) {
        Ok(prefer) => prefer,
        Err(message) => return bad_request(&message),
    };
    let licences = read_licences(params.licence.as_deref());
    let mut available = Map::new();
    let mut unavailable = Vec::new();
    for (name, entry) in &file.capabilities {
        let reply = answer(name, entry, &config.media, licences.as_deref(), prefer, TOP);
        if reply["ranked"].as_array().is_some_and(|r| !r.is_empty()) {
            available.insert(name.clone(), reply);
        } else {
            unavailable.push(name.clone());
        }
    }
    Json(json!({
        "configured": true,
        "generated": file.generated,
        "capabilities": available,
        "unavailable": unavailable,
    }))
    .into_response()
}

/// `GET /v1/recommend`
pub async fn recommend(State(state): State<AppState>, Query(params): Query<AskParams>) -> Response {
    let Some(capability) = params.capability.as_deref() else {
        if params.task.is_some() {
            let text = RecommendParams {
                task: params.task,
                context: params.context,
                max_load_s: params.max_load_s,
                prefer: params.prefer,
            };
            return pick(State(state), Query(text)).await;
        }
        return bad_request("capability is required (or task, for a text model)");
    };
    let config = state.config_snapshot().await;
    let file = match read(&state.base_config).await {
        Ok(file) => file,
        Err(reply) => return reply,
    };
    let Some(entry) = file.capabilities.get(capability) else {
        let known: Vec<&str> = file.capabilities.keys().map(String::as_str).collect();
        return bad_request(&format!(
            "unknown capability {capability:?}; known: {}",
            known.join(", ")
        ));
    };
    let prefer = match read_prefer(params.prefer.as_deref()) {
        Ok(prefer) => prefer,
        Err(message) => return bad_request(&message),
    };
    let licences = read_licences(params.licence.as_deref());
    let limit = params.limit.unwrap_or(TOP).clamp(1, TOP);
    let mut reply = answer(
        capability,
        entry,
        &config.media,
        licences.as_deref(),
        prefer,
        limit,
    );
    reply["configured"] = json!(true);
    reply["profiles_generated"] = json!(file.generated);
    Json(reply).into_response()
}
