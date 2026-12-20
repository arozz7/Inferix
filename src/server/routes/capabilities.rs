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
use crate::server::media::catalog::build as catalog;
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

/// The ids this server can serve now: the same list as `GET /v1/media/models`, so a
/// model counts as set up exactly when the catalog offers it (image, video, upscale,
/// speech, music, stems, notes, mesh, similarity and sound effects).
fn set_up_ids(media: &MediaConfig) -> Vec<String> {
    catalog(media, None, None)["available_models"]
        .as_array()
        .map(|models| {
            models
                .iter()
                .filter_map(|m| m["id"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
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
    let set_up = set_up_ids(media);
    let (ranked, excluded) = choose(entry, &|model| set_up.iter().any(|id| id == model), &ask);
    json!({
        "capability": name,
        "description": entry.description,
        "ranked": ranked,
        "excluded": excluded,
    })
}

/// The reply of `GET /v1/capabilities`: the capabilities with something set up, and the
/// names of those without.
fn list_reply(
    file: &Capabilities,
    media: &MediaConfig,
    licence: Option<&str>,
    prefer: Option<&str>,
) -> Result<Value, String> {
    let prefer = read_prefer(prefer)?;
    let licences = read_licences(licence);
    let mut available = Map::new();
    let mut unavailable = Vec::new();
    for (name, entry) in &file.capabilities {
        let reply = answer(name, entry, media, licences.as_deref(), prefer, TOP);
        if reply["ranked"].as_array().is_some_and(|r| !r.is_empty()) {
            available.insert(name.clone(), reply);
        } else {
            unavailable.push(name.clone());
        }
    }
    Ok(json!({
        "configured": true,
        "generated": file.generated,
        "capabilities": available,
        "unavailable": unavailable,
    }))
}

/// The reply of `GET /v1/recommend?capability=...`.
fn recommend_reply(
    file: &Capabilities,
    media: &MediaConfig,
    params: &AskParams,
) -> Result<Value, String> {
    let capability = params.capability.as_deref().unwrap_or_default();
    let Some(entry) = file.capabilities.get(capability) else {
        let known: Vec<&str> = file.capabilities.keys().map(String::as_str).collect();
        return Err(format!(
            "unknown capability {capability:?}; known: {}",
            known.join(", ")
        ));
    };
    let prefer = read_prefer(params.prefer.as_deref())?;
    let licences = read_licences(params.licence.as_deref());
    let limit = params.limit.unwrap_or(TOP).clamp(1, TOP);
    let mut reply = answer(capability, entry, media, licences.as_deref(), prefer, limit);
    reply["configured"] = json!(true);
    reply["profiles_generated"] = json!(file.generated);
    Ok(reply)
}

/// `GET /v1/capabilities`
pub async fn list(State(state): State<AppState>, Query(params): Query<ListParams>) -> Response {
    let config = state.config_snapshot().await;
    let file = match read(&state.base_config).await {
        Ok(file) => file,
        Err(reply) => return reply,
    };
    match list_reply(
        &file,
        &config.media,
        params.licence.as_deref(),
        params.prefer.as_deref(),
    ) {
        Ok(reply) => Json(reply).into_response(),
        Err(message) => bad_request(&message),
    }
}

/// `GET /v1/recommend`
pub async fn recommend(State(state): State<AppState>, Query(params): Query<AskParams>) -> Response {
    if params.capability.is_none() {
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
    }
    let config = state.config_snapshot().await;
    let file = match read(&state.base_config).await {
        Ok(file) => file,
        Err(reply) => return reply,
    };
    match recommend_reply(&file, &config.media, &params) {
        Ok(reply) => Json(reply).into_response(),
        Err(message) => bad_request(&message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::capabilities::types::parse;

    const EXAMPLE: &str = include_str!("../../../docs/capability-profiles.example.json");

    fn file() -> Capabilities {
        parse(EXAMPLE).unwrap()
    }

    fn media(names: &[&str]) -> MediaConfig {
        let models: String = names
            .iter()
            .map(|n| format!("[[models]]\nname = \"{n}\"\nargs = []\n"))
            .collect();
        toml::from_str(&format!("sd_server_path = \"sd-server\"\n{models}"))
            .expect("media settings must parse")
    }

    fn ask(capability: &str) -> AskParams {
        AskParams {
            capability: Some(capability.into()),
            licence: None,
            prefer: None,
            limit: None,
            task: None,
            context: None,
            max_load_s: None,
        }
    }

    fn models(reply: &Value) -> Vec<&str> {
        reply["ranked"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["model"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn the_list_has_only_what_is_set_up_and_names_the_rest() {
        let reply = list_reply(&file(), &media(&["example-fast"]), None, None).unwrap();

        assert_eq!(reply["configured"], true);
        assert_eq!(reply["generated"], "2026-01-01");
        assert_eq!(
            models(&reply["capabilities"]["image.generate"]),
            ["example-fast"]
        );
        assert_eq!(
            models(&reply["capabilities"]["image.edit"]),
            ["example-fast"]
        );
        assert_eq!(reply["unavailable"], json!([]));
    }

    #[test]
    fn a_capability_with_nothing_set_up_is_unavailable() {
        let reply = list_reply(&file(), &media(&[]), None, None).unwrap();

        assert_eq!(reply["capabilities"], json!({}));
        assert_eq!(
            reply["unavailable"],
            json!(["image.edit", "image.generate"])
        );
    }

    #[test]
    fn the_list_applies_the_licence_filter() {
        let set_up = media(&["example-fast", "example-slow"]);

        let reply = list_reply(&file(), &set_up, Some("research-personal"), None).unwrap();

        assert_eq!(
            models(&reply["capabilities"]["image.generate"]),
            ["example-slow"]
        );
        assert_eq!(reply["unavailable"], json!(["image.edit"]));
    }

    #[test]
    fn a_prefer_word_that_is_not_known_is_refused() {
        let error = list_reply(&file(), &media(&[]), None, Some("cheap")).unwrap_err();

        assert_eq!(error, "prefer must be quality or speed, not \"cheap\"");
    }

    #[test]
    fn a_recommendation_ranks_one_capability_and_says_when_the_file_was_made() {
        let set_up = media(&["example-fast", "example-slow", "example-missing"]);

        let reply = recommend_reply(&file(), &set_up, &ask("image.generate")).unwrap();

        assert_eq!(reply["configured"], true);
        assert_eq!(reply["profiles_generated"], "2026-01-01");
        assert_eq!(reply["capability"], "image.generate");
        assert_eq!(
            models(&reply),
            ["example-fast", "example-slow", "example-missing"]
        );
    }

    #[test]
    fn speed_and_limit_are_honoured_and_the_limit_stops_at_three() {
        let set_up = media(&["example-fast", "example-slow", "example-missing"]);
        let mut params = ask("image.generate");
        params.prefer = Some("speed".into());
        params.limit = Some(2);

        let reply = recommend_reply(&file(), &set_up, &params).unwrap();
        assert_eq!(models(&reply), ["example-fast", "example-missing"]);

        params.limit = Some(50);
        let reply = recommend_reply(&file(), &set_up, &params).unwrap();
        assert_eq!(models(&reply).len(), 3);
    }

    #[test]
    fn an_unknown_capability_gets_the_list_of_known_ones() {
        let error = recommend_reply(&file(), &media(&[]), &ask("image.dance")).unwrap_err();

        assert_eq!(
            error,
            "unknown capability \"image.dance\"; known: image.edit, image.generate"
        );
    }
}
