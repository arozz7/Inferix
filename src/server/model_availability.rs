//! Telling clients which models cannot run, and why.
//!
//! A registry entry is unavailable when a file it needs is missing. `/v1/models` marks such
//! entries, an explicit request for one is answered with the reason (never by quietly
//! using another model), and replies carry `X-Inferix-Fallback` while the server runs a
//! later choice of `default_models`.

use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;

use crate::config::{apply_definition, missing_file, ModelDefinition};
use crate::model::registry::ModelRegistry;
use crate::server::AppState;

/// Response header set while the server runs something other than its first choice.
pub const FALLBACK_HEADER: &str = "x-inferix-fallback";

/// Why `def` cannot run, or `None` when its files are all present.
pub(super) fn unavailable_reason(state: &AppState, def: &ModelDefinition) -> Option<String> {
    missing_file(&apply_definition(&state.base_config, def))
}

impl AppState {
    /// The answer to a client that asks for a model that cannot run: the reason and the
    /// models that can. `None` when the model is known and can run, or is not known at
    /// all (an unknown name is left to the existing handling).
    pub async fn unavailable_message(&self, requested: &str) -> Option<String> {
        let current = self.current_model_name().await;
        if ModelRegistry::matches_current(requested, &current, &self.base_config.models) {
            return None;
        }
        let def = ModelRegistry::resolve(requested, &self.base_config)?;
        let reason = unavailable_reason(self, &def)?;
        let available: Vec<&str> = self
            .base_config
            .models
            .iter()
            .filter(|d| unavailable_reason(self, d).is_none())
            .map(|d| d.name.as_str())
            .collect();
        Some(format!(
            "Model '{}' is unavailable: {reason}. Available models: {}.",
            def.name,
            available.join(", ")
        ))
    }

    /// The fallback header text, while the model started after the first choice still runs.
    async fn fallback_note(&self) -> Option<HeaderValue> {
        let text = self.startup.header_value()?;
        let running = self.config_snapshot().await;
        if running.model.model_path != self.startup.loaded_path {
            return None;
        }
        HeaderValue::from_str(&text).ok()
    }
}

/// Middleware: add `X-Inferix-Fallback` to `/v1/` replies while a fallback model runs.
pub(super) async fn fallback_header(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let versioned = request.uri().path().starts_with("/v1/");
    let mut response = next.run(request).await;
    if versioned {
        if let Some(value) = state.fallback_note().await {
            response.headers_mut().insert(FALLBACK_HEADER, value);
        }
    }
    response
}
