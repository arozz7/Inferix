use std::path::PathBuf;

use serde_json::{json, Value};

use super::images::{prepare, ImageJob, Rejected};
use crate::config::{LoraConfig, LoraStyle, MediaConfig, MediaModel};

/// A folder with one LoRA in the right naming and one in another, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("inferix-loras-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        write(&dir, "good.safetensors", "diffusion_model.a.lora_A.weight");
        write(&dir, "raw.safetensors", "transformer.a.lora_A.weight");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(dir: &std::path::Path, name: &str, layer: &str) {
    let header = json!({"__metadata__": {}, layer: {}}).to_string();
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend_from_slice(header.as_bytes());
    std::fs::write(dir.join(name), bytes).unwrap();
}

fn style(name: &str, file: &str, strength: f32) -> LoraStyle {
    LoraStyle {
        name: name.into(),
        file: file.into(),
        models: vec!["klein".into()],
        strength,
    }
}

fn ask(request: Value) -> Result<ImageJob, Rejected> {
    let folder = Folder::new();
    let model = |name: &str| MediaModel {
        name: name.into(),
        ..MediaModel::default()
    };
    let media = MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![model("klein"), model("other")],
        lora: LoraConfig {
            dir: Some(folder.0.clone()),
            styles: vec![
                style("ink", "good.safetensors", 0.5),
                style("raw", "raw.safetensors", 1.0),
                style("gone", "gone.safetensors", 1.0),
            ],
        },
        ..MediaConfig::default()
    };
    let mut body = json!({"prompt": "a knight"});
    for (key, value) in request.as_object().unwrap() {
        body[key] = value.clone();
    }
    prepare(body.to_string().as_bytes(), &media, 7)
}

fn refusal(request: Value) -> String {
    match ask(request) {
        Err(Rejected::Invalid(message)) => message,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_request_without_a_lora_sends_none() {
    assert!(ask(json!({})).unwrap().body.get("lora").is_none());
}

#[test]
fn a_named_lora_is_sent_as_its_file_at_its_configured_strength() {
    let job = ask(json!({"lora": {"name": "ink"}})).unwrap();
    assert_eq!(
        job.body["lora"],
        json!([{"path": "good.safetensors", "multiplier": 0.5}])
    );
}

#[test]
fn the_requests_strength_scales_the_configured_one() {
    let job = ask(json!({"lora": {"name": "ink", "strength": 1.5}})).unwrap();
    assert_eq!(job.body["lora"][0]["multiplier"], 0.75);
}

#[test]
fn strength_has_limits() {
    for strength in [0.0, -1.0, 2.5] {
        let message = refusal(json!({"lora": {"name": "ink", "strength": strength}}));
        assert!(message.contains("strength"), "{message}");
    }
}

#[test]
fn only_configured_names_are_accepted() {
    for name in ["nope", "good.safetensors", "../ink"] {
        assert!(refusal(json!({"lora": {"name": name}})).contains("available"));
    }
}

#[test]
fn a_lora_is_only_for_the_models_it_was_trained_for() {
    let message = refusal(json!({"model": "other", "lora": {"name": "ink"}}));
    assert!(message.contains("no `lora` is available for other"));
}

#[test]
fn a_file_in_another_naming_is_refused() {
    assert!(refusal(json!({"lora": {"name": "raw"}})).contains("convert"));
}

#[test]
fn a_file_that_is_not_there_is_refused() {
    assert!(refusal(json!({"lora": {"name": "gone"}})).contains("missing"));
}

#[test]
fn a_request_cannot_name_a_file() {
    let message = refusal(json!({"lora": {"name": "ink", "path": "x.safetensors"}}));
    assert!(message.contains("invalid request"));
}
