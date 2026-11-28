use serde::{Deserialize, Serialize};

/// HTTP server configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Bind address (default: `"127.0.0.1"`).
    pub host: String,
    /// Listen port (default: `7432`).
    pub port: u16,
    /// Maximum number of requests processed concurrently (default: `4`).
    pub max_concurrent_requests: usize,
    /// Removed setting, read only so that startup can tell users to delete it.
    /// There is no request time limit.
    #[serde(
        default,
        rename = "request_timeout_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub removed_request_timeout_secs: Option<u64>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 7432,
            max_concurrent_requests: 4,
            removed_request_timeout_secs: None,
        }
    }
}
