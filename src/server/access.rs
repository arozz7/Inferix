//! Who may use the API.
//!
//! Every request is checked for the website it comes from, so that a page open
//! in a browser cannot use the server. Other devices must also send the API key.
//! The sender is taken from the connection, never from a request header.

use std::net::IpAddr;

use axum::http::header::{AUTHORIZATION, ORIGIN};
use axum::http::HeaderMap;

use crate::config::{ApiKey, ServerConfig};

/// Header Anthropic clients put the key in.
const API_KEY_HEADER: &str = "x-api-key";

/// Host names a page served by this machine can have.
const LOCAL_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// Why a request is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// A web page that is neither local nor listed.
    #[error(
        "requests from this website are refused; to allow it, add its origin to \
         [server] allowed_origins"
    )]
    ForeignOrigin,
    /// Another device, and the server has no key to ask for.
    #[error("requests from other devices are refused until [server] api_key is set")]
    NoKeyConfigured,
    /// Another device without the right key.
    #[error("missing or wrong API key")]
    WrongKey,
}

/// The access rules from the server settings.
pub struct AccessPolicy {
    api_key: Option<ApiKey>,
    allowed_origins: Vec<String>,
}

impl AccessPolicy {
    /// Take the rules from `server`.
    pub fn new(server: &ServerConfig) -> Self {
        Self {
            api_key: server.usable_key().cloned(),
            allowed_origins: server
                .allowed_origins
                .iter()
                .map(|origin| normalize(origin.trim_end_matches('/')))
                .collect(),
        }
    }

    /// Decide on a request from `peer`. An unknown sender counts as another
    /// device.
    pub fn check(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> Result<(), Refusal> {
        self.check_origin(headers)?;
        // `to_canonical` reads an IPv4 address written in IPv6 form.
        if peer.is_some_and(|ip| ip.to_canonical().is_loopback()) {
            return Ok(());
        }
        self.check_key(headers)
    }

    /// Browsers name the page a request comes from in `Origin`; other clients
    /// normally send none.
    fn check_origin(&self, headers: &HeaderMap) -> Result<(), Refusal> {
        let all_allowed = headers.get_all(ORIGIN).iter().all(|value| {
            value.to_str().is_ok_and(|origin| {
                let origin = normalize(origin);
                is_local_origin(&origin) || self.allowed_origins.contains(&origin)
            })
        });
        if all_allowed {
            Ok(())
        } else {
            Err(Refusal::ForeignOrigin)
        }
    }

    fn check_key(&self, headers: &HeaderMap) -> Result<(), Refusal> {
        let Some(key) = &self.api_key else {
            return Err(Refusal::NoKeyConfigured);
        };
        if offered_keys(headers).any(|offered| key.matches(offered)) {
            Ok(())
        } else {
            Err(Refusal::WrongKey)
        }
    }
}

/// Scheme and host names are not case-sensitive.
fn normalize(origin: &str) -> String {
    origin.to_ascii_lowercase()
}

/// Whether a normalized origin is a page served by this machine.
fn is_local_origin(origin: &str) -> bool {
    let Some(address) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    // Only a port may follow the host name.
    LOCAL_HOSTS.iter().any(|host| {
        address.strip_prefix(host).is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix(':')
                    .is_some_and(|port| port.parse::<u16>().is_ok())
        })
    })
}

/// The keys a request carries: `x-api-key`, or `Authorization: Bearer`.
fn offered_keys(headers: &HeaderMap) -> impl Iterator<Item = &[u8]> {
    let plain = headers
        .get_all(API_KEY_HEADER)
        .iter()
        .map(|value| value.as_bytes());
    let bearer = headers.get_all(AUTHORIZATION).iter().filter_map(|value| {
        let (scheme, key) = value.to_str().ok()?.split_once(' ')?;
        scheme
            .eq_ignore_ascii_case("bearer")
            .then(|| key.trim().as_bytes())
    });
    plain.chain(bearer)
}
