pub mod admin;
pub mod anthropic;
pub mod background;
pub mod capabilities;
pub mod images;
pub mod media_models;
pub mod mesh;
pub mod metrics;
pub mod models;
pub mod music;
mod music_upload;
pub mod notes;
pub mod openai;
pub mod profiles;
pub mod reflection;
pub mod segment;
pub mod sfx;
pub mod similarity;
pub mod speech;
pub mod stems;
pub mod upscale;
pub mod video;
pub mod video_upscale;
pub mod voice_design;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::Value;

use crate::config::AppConfig;
use crate::server::hold::Hold;

/// A 503 telling the client to try again after `hold.retry_after_secs()`. Each API supplies
/// its own error body, built from the reason.
fn retry_later(hold: Hold, body: impl FnOnce(Hold) -> Value) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [("Retry-After", hold.retry_after_secs().to_string())],
        Json(body(hold)),
    )
        .into_response()
}

/// The loaded model's short name: its file name without the extension.
fn model_name(config: &AppConfig) -> String {
    config
        .model
        .model_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local-model")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_held_request_gets_the_wait_and_the_reason() {
        let hold = Hold::MediaJobs { jobs: 2 };

        let response = retry_later(
            hold,
            |hold| serde_json::json!({"code": hold.code(), "message": hold.message()}),
        );

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()["Retry-After"], "30");
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["code"], "media_jobs_running");
        assert!(body["message"].as_str().unwrap().contains("2 media jobs"));
    }
}
