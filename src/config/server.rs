use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// The key other devices send to use the API. It is never printed.
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct ApiKey(String);

impl ApiKey {
    /// Whether `offered` is this key. A blank key matches nothing. For a key of
    /// the right length, the time taken does not depend on where they differ.
    pub fn matches(&self, offered: &[u8]) -> bool {
        let key = self.0.trim().as_bytes();
        if key.is_empty() || key.len() != offered.len() {
            return false;
        }
        let differences = key
            .iter()
            .zip(offered)
            .fold(0, |found, (a, b)| found | (a ^ b));
        differences == 0
    }

    fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl From<&str> for ApiKey {
    fn from(key: &str) -> Self {
        Self(key.to_string())
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(hidden)")
    }
}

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
    /// Key that other devices must send; without one they are refused.
    /// Requests from this machine need none.
    #[serde(default, skip_serializing)]
    pub api_key: Option<ApiKey>,
    /// Website origins, besides this machine's, whose requests are accepted.
    #[serde(default)]
    pub allowed_origins: Vec<String>,
}

impl ServerConfig {
    /// The key to ask other devices for, if one is set.
    pub fn usable_key(&self) -> Option<&ApiKey> {
        self.api_key.as_ref().filter(|key| !key.is_blank())
    }

    /// A message for startup when other devices can connect but none can be
    /// let in.
    pub fn access_warning(&self) -> Option<&'static str> {
        if self.listens_only_to_this_machine() || self.usable_key().is_some() {
            return None;
        }
        Some(
            "[server] host accepts connections from the network but api_key is not set; \
             requests from other devices are refused",
        )
    }

    fn listens_only_to_this_machine(&self) -> bool {
        let host = self.host.trim_start_matches('[').trim_end_matches(']');
        host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 7432,
            max_concurrent_requests: 4,
            removed_request_timeout_secs: None,
            api_key: None,
            allowed_origins: Vec::new(),
        }
    }
}
