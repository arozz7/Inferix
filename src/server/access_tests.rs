//! Tests for [`super::access`].

use std::net::IpAddr;

use axum::http::{HeaderMap, HeaderName, HeaderValue};

use super::access::{AccessPolicy, Refusal};
use crate::config::ServerConfig;

const KEY: &str = "test-key-123";
const THIS_MACHINE: &str = "127.0.0.1";
const OTHER_DEVICE: &str = "192.168.1.20";

fn policy(api_key: Option<&str>, allowed_origins: &[&str]) -> AccessPolicy {
    AccessPolicy::new(&ServerConfig {
        api_key: api_key.map(Into::into),
        allowed_origins: allowed_origins.iter().map(ToString::to_string).collect(),
        ..ServerConfig::default()
    })
}

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.append(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

fn check(policy: &AccessPolicy, peer: &str, pairs: &[(&str, &str)]) -> Result<(), Refusal> {
    let peer: IpAddr = peer.parse().unwrap();
    policy.check(Some(peer), &headers(pairs))
}

#[test]
fn this_machine_needs_no_key() {
    for key in [None, Some(KEY)] {
        assert_eq!(check(&policy(key, &[]), THIS_MACHINE, &[]), Ok(()));
    }
}

#[test]
fn every_form_of_loopback_counts_as_this_machine() {
    for peer in ["127.0.0.1", "127.0.0.2", "::1", "::ffff:127.0.0.1"] {
        assert_eq!(check(&policy(None, &[]), peer, &[]), Ok(()), "{peer}");
    }
}

#[test]
fn a_key_sent_from_this_machine_is_ignored() {
    // Local clients often send a placeholder such as "none".
    let sent = [("authorization", "Bearer none"), ("x-api-key", "none")];

    assert_eq!(check(&policy(Some(KEY), &[]), THIS_MACHINE, &sent), Ok(()));
}

#[test]
fn pages_served_from_this_machine_are_allowed() {
    for origin in [
        "http://localhost",
        "http://localhost:3000",
        "https://127.0.0.1",
        "http://127.0.0.1:7432",
        "http://[::1]:8080",
        "HTTP://LocalHost:3000",
    ] {
        let result = check(&policy(None, &[]), THIS_MACHINE, &[("origin", origin)]);

        assert_eq!(result, Ok(()), "{origin}");
    }
}

#[test]
fn other_websites_are_refused_even_from_this_machine() {
    for origin in [
        "http://example.com",
        "http://localhost.example.com",
        "http://127.0.0.1.example.com",
        "http://localhost@example.com",
        "http://localhost:3000@example.com",
        "http://localhost:3000.example.com",
        "http://localhost:abc",
        "http://localhost:",
        "http://localhost/page",
        "http://192.168.1.20:3000",
        "chrome-extension://abcdef",
        "tauri://localhost",
        "file://",
        "null",
        "",
    ] {
        let result = check(&policy(None, &[]), THIS_MACHINE, &[("origin", origin)]);

        assert_eq!(result, Err(Refusal::ForeignOrigin), "{origin}");
    }
}

#[test]
fn every_origin_sent_must_be_allowed() {
    let sent = [
        ("origin", "http://localhost"),
        ("origin", "http://example.com"),
    ];

    let result = check(&policy(None, &[]), THIS_MACHINE, &sent);

    assert_eq!(result, Err(Refusal::ForeignOrigin));
}

#[test]
fn an_unreadable_origin_is_refused() {
    let mut sent = HeaderMap::new();
    sent.insert("origin", HeaderValue::from_bytes(b"http://\xff").unwrap());

    let result = policy(None, &[]).check(Some(THIS_MACHINE.parse().unwrap()), &sent);

    assert_eq!(result, Err(Refusal::ForeignOrigin));
}

#[test]
fn listed_origins_are_allowed() {
    let policy = policy(None, &["https://Chat.Example.com/", "app://my-editor"]);

    for origin in ["https://chat.example.com", "app://my-editor"] {
        let result = check(&policy, THIS_MACHINE, &[("origin", origin)]);

        assert_eq!(result, Ok(()), "{origin}");
    }
    let result = check(
        &policy,
        THIS_MACHINE,
        &[("origin", "https://chat.example.com:444")],
    );
    assert_eq!(result, Err(Refusal::ForeignOrigin));
}

#[test]
fn other_devices_are_refused_when_no_key_is_set() {
    for key in [None, Some(""), Some("   ")] {
        let sent = [("authorization", "Bearer ")];

        let result = check(&policy(key, &[]), OTHER_DEVICE, &sent);

        assert_eq!(result, Err(Refusal::NoKeyConfigured), "{key:?}");
    }
}

#[test]
fn other_devices_may_send_the_key_either_way() {
    let bearer = format!("Bearer {KEY}");
    let lower = format!("bearer {KEY}");
    for sent in [
        ("authorization", bearer.as_str()),
        ("authorization", lower.as_str()),
        ("x-api-key", KEY),
    ] {
        let result = check(&policy(Some(KEY), &[]), OTHER_DEVICE, &[sent]);

        assert_eq!(result, Ok(()), "{sent:?}");
    }
}

#[test]
fn one_matching_key_is_enough() {
    let sent = [("authorization", "Bearer none"), ("x-api-key", KEY)];

    assert_eq!(check(&policy(Some(KEY), &[]), OTHER_DEVICE, &sent), Ok(()));
}

#[test]
fn other_devices_are_refused_without_the_right_key() {
    let basic = format!("Basic {KEY}");
    let longer = format!("{KEY}4");
    let cases: [&[(&str, &str)]; 6] = [
        &[],
        &[("x-api-key", "wrong-key-123")],
        &[("x-api-key", &KEY[..KEY.len() - 1])],
        &[("x-api-key", &longer)],
        &[("authorization", &basic)],
        &[("authorization", KEY)],
    ];
    for sent in cases {
        let result = check(&policy(Some(KEY), &[]), OTHER_DEVICE, sent);

        assert_eq!(result, Err(Refusal::WrongKey), "{sent:?}");
    }
}

#[test]
fn a_listed_origin_does_not_replace_the_key() {
    let policy = policy(Some(KEY), &["https://chat.example.com"]);

    let sent = [("origin", "https://chat.example.com")];

    assert_eq!(check(&policy, OTHER_DEVICE, &sent), Err(Refusal::WrongKey));
}

#[test]
fn the_key_does_not_allow_another_website() {
    let sent = [("origin", "http://example.com"), ("x-api-key", KEY)];

    let result = check(&policy(Some(KEY), &[]), OTHER_DEVICE, &sent);

    assert_eq!(result, Err(Refusal::ForeignOrigin));
}

#[test]
fn an_unknown_sender_counts_as_another_device() {
    let policy = policy(Some(KEY), &[]);

    assert_eq!(
        policy.check(None, &HeaderMap::new()),
        Err(Refusal::WrongKey)
    );
}

#[test]
fn forwarding_headers_do_not_make_a_device_local() {
    let sent = [("x-forwarded-for", "127.0.0.1"), ("host", "localhost:7432")];

    let result = check(&policy(Some(KEY), &[]), OTHER_DEVICE, &sent);

    assert_eq!(result, Err(Refusal::WrongKey));
}
