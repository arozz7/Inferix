//! Tests for [`super::switch`]: how a named model's settings are built.

use std::path::PathBuf;

use super::switch::{apply_definition, apply_load_request};
use super::{AppConfig, KvType, LoadConfig, ModelDefinition};

const BASE_MODEL: &str = "/models/base.gguf";
const OTHER_MODEL: &str = "/models/other.gguf";

/// A startup configuration that uses two GPUs and a vision projector.
fn base() -> AppConfig {
    let mut config = AppConfig::default();
    config.model.model_path = BASE_MODEL.into();
    config.model.mmproj_path = Some("/models/base-mmproj.gguf".into());
    config.model.context_size = 262_144;
    config.model.main_gpu = -1;
    config.model.tensor_split = vec![1.0, 2.6];
    config.model.devices = vec!["Vulkan0".into(), "Vulkan1".into()];
    config.model.ubatch_size = Some(512);
    config.backend.binary_path = "/llama/base-server".into();
    config.backend.temperature = Some(1.0);
    config.backend.top_k = Some(20);
    config.backend.extra_flags = vec!["--parallel".into(), "1".into()];
    config.kv_cache.memory_budget_mb = Some(32_768);
    config
}

fn entry(path: &str) -> ModelDefinition {
    ModelDefinition {
        name: "entry".into(),
        path: PathBuf::from(path),
        ..ModelDefinition::default()
    }
}

fn entry_with_flags() -> ModelDefinition {
    ModelDefinition {
        load: Some(LoadConfig {
            temperature: Some(0.2),
            extra_flags: vec!["--n-cpu-moe".into(), "27".into()],
            ..LoadConfig::default()
        }),
        ..entry(OTHER_MODEL)
    }
}

#[test]
fn switching_twice_leaves_no_earlier_overrides() {
    let base = base();
    let _first = apply_definition(&base, &entry_with_flags());

    let second = apply_definition(&base, &entry("/models/third.gguf"));

    assert_eq!(second.backend.temperature, Some(1.0));
    assert_eq!(second.backend.extra_flags, base.backend.extra_flags);
}

#[test]
fn extra_flags_are_not_repeated() {
    let base = base();

    let once = apply_definition(&base, &entry_with_flags());
    let again = apply_definition(&base, &entry_with_flags());

    assert_eq!(once.backend.extra_flags, again.backend.extra_flags);
    assert_eq!(
        again.backend.extra_flags,
        ["--parallel", "1", "--n-cpu-moe", "27"]
    );
}

#[test]
fn applying_a_definition_leaves_the_base_unchanged() {
    let base = base();

    let _switched = apply_definition(&base, &entry_with_flags());

    assert_eq!(base.model.model_path, PathBuf::from(BASE_MODEL));
    assert_eq!(base.backend.temperature, Some(1.0));
}

#[test]
fn entry_without_projector_gets_none() {
    let switched = apply_definition(&base(), &entry(OTHER_MODEL));

    assert_eq!(switched.model.mmproj_path, None);
}

#[test]
fn entry_with_projector_uses_it() {
    let def = ModelDefinition {
        mmproj_path: Some("/models/other-mmproj.gguf".into()),
        ..entry(OTHER_MODEL)
    };

    let switched = apply_definition(&base(), &def);

    assert_eq!(
        switched.model.mmproj_path,
        Some("/models/other-mmproj.gguf".into())
    );
}

#[test]
fn base_model_keeps_base_projector_and_gpus() {
    let base = base();

    let switched = apply_definition(&base, &entry(BASE_MODEL));

    assert_eq!(switched.model.mmproj_path, base.model.mmproj_path);
    assert_eq!(switched.model.devices, base.model.devices);
    assert_eq!(switched.model.tensor_split, base.model.tensor_split);
}

#[test]
fn another_model_does_not_inherit_gpu_settings() {
    let mut base = base();
    base.model.main_gpu = 1;

    let switched = apply_definition(&base, &entry(OTHER_MODEL));

    assert!(switched.model.devices.is_empty());
    assert!(switched.model.tensor_split.is_empty());
    assert_eq!(switched.model.main_gpu, -1);
}

#[test]
fn entry_gpu_settings_are_used() {
    let def = ModelDefinition {
        devices: Some(vec!["Vulkan1".into()]),
        main_gpu: Some(0),
        tensor_split: Some(vec![3.0, 1.0]),
        ..entry(OTHER_MODEL)
    };

    let switched = apply_definition(&base(), &def);

    assert_eq!(switched.model.devices, ["Vulkan1"]);
    assert_eq!(switched.model.main_gpu, 0);
    assert_eq!(switched.model.tensor_split, [3.0, 1.0]);
}

#[test]
fn model_context_size_replaces_base() {
    let def = ModelDefinition {
        context_size: Some(131_072),
        ..entry(OTHER_MODEL)
    };

    assert_eq!(apply_definition(&base(), &def).model.context_size, 131_072);
}

#[test]
fn model_ubatch_replaces_base() {
    let def = ModelDefinition {
        ubatch_size: Some(256),
        ..entry(OTHER_MODEL)
    };

    assert_eq!(apply_definition(&base(), &def).model.ubatch_size, Some(256));
}

#[test]
fn model_binary_path_replaces_base() {
    let def = ModelDefinition {
        binary_path: Some("/llama/new-server".into()),
        ..entry(OTHER_MODEL)
    };

    let switched = apply_definition(&base(), &def);

    assert_eq!(
        switched.backend.binary_path,
        PathBuf::from("/llama/new-server")
    );
}

#[test]
fn model_kv_types_replace_base() {
    let def = ModelDefinition {
        type_k: Some(KvType::Q8_0),
        type_v: Some(KvType::Q4_0),
        ..entry(OTHER_MODEL)
    };

    let switched = apply_definition(&base(), &def);

    assert_eq!(switched.kv_cache.type_k, KvType::Q8_0);
    assert_eq!(switched.kv_cache.type_v, KvType::Q4_0);
}

#[test]
fn model_memory_budget_replaces_base() {
    let def = ModelDefinition {
        memory_budget_mb: Some(8192),
        ..entry(OTHER_MODEL)
    };

    let switched = apply_definition(&base(), &def);

    assert_eq!(switched.kv_cache.memory_budget_mb, Some(8192));
}

#[test]
fn model_top_k_replaces_base() {
    let def = ModelDefinition {
        load: Some(LoadConfig {
            top_k: Some(0),
            ..LoadConfig::default()
        }),
        ..entry(OTHER_MODEL)
    };

    assert_eq!(apply_definition(&base(), &def).backend.top_k, Some(0));
}

#[test]
fn admin_load_does_not_keep_previous_projector() {
    let loaded = apply_load_request(&base(), OTHER_MODEL.into(), None, None);

    assert_eq!(loaded.model.model_path, PathBuf::from(OTHER_MODEL));
    assert_eq!(loaded.model.mmproj_path, None);
}

#[test]
fn admin_load_uses_the_entry_with_the_same_path_then_the_request() {
    let mut base = base();
    base.models.push(ModelDefinition {
        devices: Some(vec!["Vulkan1".into()]),
        context_size: Some(131_072),
        ..entry(OTHER_MODEL)
    });

    let loaded = apply_load_request(&base, OTHER_MODEL.into(), Some(4096), Some(10));

    assert_eq!(loaded.model.devices, ["Vulkan1"]);
    assert_eq!(loaded.model.context_size, 4096);
    assert_eq!(loaded.model.n_gpu_layers, 10);
}

#[test]
fn reapplying_the_loaded_model_changes_nothing() {
    let base = base();

    let same = apply_definition(&base, &entry(BASE_MODEL));
    let different = apply_definition(&base, &entry(OTHER_MODEL));

    assert!(base.same_settings(&same));
    assert!(!base.same_settings(&different));
}

#[test]
fn entries_sharing_a_file_differ_by_their_load_flags() {
    let base = base();
    let plain = apply_definition(&base, &entry(OTHER_MODEL));
    let adapted = apply_definition(
        &base,
        &ModelDefinition {
            path: OTHER_MODEL.into(),
            ..entry_with_flags()
        },
    );

    assert!(!plain.same_settings(&adapted));
    assert!(!adapted.same_settings(&plain));
    assert!(plain.same_settings(&apply_definition(&base, &entry(OTHER_MODEL))));
}
