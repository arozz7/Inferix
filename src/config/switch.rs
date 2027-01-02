//! Builds the configuration for one model from the startup configuration.
//!
//! Every switch starts from the unchanged startup configuration, so nothing set
//! by an earlier model carries over.

use std::path::PathBuf;

use super::adapters::{adapters_of, settings_entry};
use super::{AppConfig, BackendConfig, LoadConfig, ModelConfig, ModelDefinition};

/// The configuration to run `def` with: a copy of `base` with the entry applied.
///
/// GPU settings (`devices`, `main_gpu`, `tensor_split`) and the vision projector
/// belong to one model file. They are inherited only when `def` points at the
/// `[model]` file itself; any other model gets just what its entry names.
pub fn apply_definition(base: &AppConfig, def: &ModelDefinition) -> AppConfig {
    // An add-on runs with its base's settings, so that the two never need a reload.
    let def = settings_entry(base, def);
    let mut config = base.clone();
    config.model.adapters = adapters_of(base, def);
    if def.path != base.model.model_path {
        clear_file_specific_settings(&mut config.model);
    }
    apply_model_fields(&mut config.model, def);
    if let Some(ref binary_path) = def.binary_path {
        config.backend.binary_path = binary_path.clone();
    }
    if let Some(type_k) = def.type_k {
        config.kv_cache.type_k = type_k;
    }
    if let Some(type_v) = def.type_v {
        config.kv_cache.type_v = type_v;
    }
    if let Some(mb) = def.memory_budget_mb {
        config.kv_cache.memory_budget_mb = Some(mb);
    }
    if let Some(ref load) = def.load {
        apply_load_overrides(&mut config.backend, load.clone());
    }
    config
}

/// The configuration for an explicit load request (`POST /v1/admin/load`).
///
/// Uses the first registry entry with the same path, if there is one, and then
/// the values given in the request.
pub fn apply_load_request(
    base: &AppConfig,
    model_path: PathBuf,
    context_size: Option<u32>,
    n_gpu_layers: Option<i32>,
) -> AppConfig {
    let mut def = base
        .models
        .iter()
        .find(|entry| entry.base.is_none() && entry.path == model_path)
        .cloned()
        .unwrap_or_else(|| ModelDefinition {
            path: model_path,
            ..ModelDefinition::default()
        });
    def.context_size = context_size.or(def.context_size);
    def.n_gpu_layers = n_gpu_layers.or(def.n_gpu_layers);
    apply_definition(base, &def)
}

fn clear_file_specific_settings(model: &mut ModelConfig) {
    let unset = ModelConfig::default();
    model.mmproj_path = unset.mmproj_path;
    model.devices = unset.devices;
    model.main_gpu = unset.main_gpu;
    model.tensor_split = unset.tensor_split;
}

fn apply_model_fields(model: &mut ModelConfig, def: &ModelDefinition) {
    model.model_path = def.path.clone();
    if let Some(ref mmproj) = def.mmproj_path {
        model.mmproj_path = Some(mmproj.clone());
    }
    if let Some(ref devices) = def.devices {
        model.devices = devices.clone();
    }
    if let Some(gpu) = def.main_gpu {
        model.main_gpu = gpu;
    }
    if let Some(ref split) = def.tensor_split {
        model.tensor_split = split.clone();
    }
    if let Some(ctx) = def.context_size {
        model.context_size = ctx;
    }
    if let Some(layers) = def.n_gpu_layers {
        model.n_gpu_layers = layers;
    }
    if let Some(batch) = def.batch_size {
        model.batch_size = batch;
    }
    if let Some(ubatch) = def.ubatch_size {
        model.ubatch_size = Some(ubatch);
    }
}

/// Merge a model's `[models.load]` overrides onto `[backend]`. `Some` fields
/// win; `extra_flags` are appended after the global ones.
fn apply_load_overrides(backend: &mut BackendConfig, load: LoadConfig) {
    backend.spec_type = load.spec_type.or(backend.spec_type.take());
    backend.spec_draft_n_max = load.spec_draft_n_max.or(backend.spec_draft_n_max);
    backend.draft_model = load.draft_model.or(backend.draft_model.take());
    backend.chat_template_kwargs = load
        .chat_template_kwargs
        .or(backend.chat_template_kwargs.take());
    backend.reasoning_preserve = load.reasoning_preserve.or(backend.reasoning_preserve);
    backend.temperature = load.temperature.or(backend.temperature);
    backend.top_p = load.top_p.or(backend.top_p);
    backend.top_k = load.top_k.or(backend.top_k);
    backend.min_p = load.min_p.or(backend.min_p);
    backend.extra_flags.extend(load.extra_flags);
}
