//! Tests for [`super::server`].

use super::{AppConfig, ServerConfig};

fn server(toml_text: &str) -> ServerConfig {
    let text = format!(
        "[server]\nhost = \"0.0.0.0\"\nport = 7432\nmax_concurrent_requests = 4\n{toml_text}"
    );
    toml::from_str::<AppConfig>(&text).unwrap().server
}

#[test]
fn access_settings_are_read() {
    let server = server("api_key = \"s3cret\"\nallowed_origins = [\"app://editor\"]\n");

    assert!(server.api_key.unwrap().matches(b"s3cret"));
    assert_eq!(server.allowed_origins, ["app://editor"]);
}

#[test]
fn existing_files_without_access_settings_still_load() {
    let server = server("");

    assert!(server.api_key.is_none());
    assert!(server.allowed_origins.is_empty());
}

#[test]
fn the_key_is_never_printed_or_written_out() {
    let server = server("api_key = \"s3cret\"\n");
    let config = AppConfig {
        server,
        ..AppConfig::default()
    };

    let debug = format!("{config:?}");
    let json = serde_json::to_string(&config).unwrap();

    assert!(!debug.contains("s3cret"), "{debug}");
    assert!(!json.contains("s3cret"), "{json}");
}

#[test]
fn listening_on_the_network_without_a_key_is_warned_about() {
    for text in ["", "api_key = \"\"\n"] {
        assert!(server(text).access_warning().is_some(), "{text:?}");
    }
    assert!(server("api_key = \"s3cret\"\n").access_warning().is_none());
}

#[test]
fn listening_only_to_this_machine_needs_no_warning() {
    for host in ["127.0.0.1", "localhost", "::1", "[::1]"] {
        let server = ServerConfig {
            host: host.into(),
            ..ServerConfig::default()
        };

        assert_eq!(server.access_warning(), None, "{host}");
    }
}
