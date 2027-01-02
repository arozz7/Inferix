use serde_json::{json, Value};

use super::adapter_request::{for_chat, for_messages, switch_off};
use crate::config::Adapter;

fn adapters() -> Vec<Adapter> {
    ["Cyber", "Other"]
        .map(|name| Adapter {
            name: name.into(),
            path: format!("/m/{name}.gguf").into(),
            scale: 1.0,
        })
        .to_vec()
}

fn scales(first: f64, second: f64) -> Value {
    json!([{"id": 0, "scale": first}, {"id": 1, "scale": second}])
}

#[test]
fn only_the_exact_name_turns_an_add_on_on() {
    for (requested, expected, applied) in [
        ("Cyber", scales(1.0, 0.0), Some("Cyber")),
        ("cyber", scales(1.0, 0.0), Some("Cyber")),
        ("Other", scales(0.0, 1.0), Some("Other")),
        ("/models/Cyber.gguf", scales(1.0, 0.0), Some("Cyber")),
        ("stock", scales(0.0, 0.0), None),
        ("cyb", scales(0.0, 0.0), None),
        ("local", scales(0.0, 0.0), None),
        ("", scales(0.0, 0.0), None),
    ] {
        let mut body = json!({});

        let name = for_chat(&mut body, &adapters(), requested);

        assert_eq!(body["lora"], expected, "{requested}");
        assert_eq!(name.as_deref(), applied, "{requested}");
    }
}

#[test]
fn a_clients_own_choice_is_overwritten_on_both_apis() {
    let asked = scales(1.0, 1.0);
    let mut chat = json!({"lora": asked});
    let mut messages = json!({"lora": asked, "extra_params": {"lora": asked, "min_p": 0.1}});

    for_chat(&mut chat, &adapters(), "stock");
    for_messages(&mut messages, &adapters(), "stock");

    assert_eq!(chat["lora"], scales(0.0, 0.0));
    assert_eq!(messages["extra_params"]["lora"], scales(0.0, 0.0));
    assert_eq!(messages["extra_params"]["min_p"], json!(0.1));
    assert_eq!(messages.get("lora"), None);
}

#[test]
fn a_clients_malformed_extra_params_cannot_hide_the_setting() {
    let mut body = json!({"extra_params": 7});

    for_messages(&mut body, &adapters(), "Cyber");

    assert_eq!(body["extra_params"]["lora"], scales(1.0, 0.0));
}

#[test]
fn an_add_on_is_applied_at_its_own_strength_on_both_apis() {
    let mut loaded = adapters();
    loaded[1].scale = 1.1;
    let mut chat = json!({});
    let mut messages = json!({});

    for_chat(&mut chat, &loaded, "Other");
    for_messages(&mut messages, &loaded, "Other");

    assert_eq!(chat["lora"], scales(0.0, 1.1));
    assert_eq!(messages["extra_params"]["lora"], scales(0.0, 1.1));
}

#[test]
fn a_model_without_add_ons_is_left_alone() {
    let mut body = json!({"messages": []});

    assert_eq!(for_chat(&mut body, &[], "Cyber"), None);
    assert_eq!(for_messages(&mut body, &[], "Cyber"), None);
    assert_eq!(body, json!({"messages": []}));
}

#[tokio::test]
async fn a_new_server_is_told_to_keep_its_add_ons_off() {
    let (seen, mut received) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let app = axum::Router::new().route(
        "/lora-adapters",
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| async move {
            seen.send(body).ok();
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let client = reqwest::Client::new();

    switch_off(&client, &url, &[]).await.unwrap();
    switch_off(&client, &url, &adapters()).await.unwrap();

    assert_eq!(received.try_recv().unwrap(), scales(0.0, 0.0));
    assert!(received.try_recv().is_err());
    assert!(switch_off(&client, &format!("{url}/missing"), &adapters())
        .await
        .is_err());
}
