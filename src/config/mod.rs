mod adapters;
#[cfg(test)]
mod adapters_tests;
mod backend;
mod background;
mod kv_cache;
mod logging;
mod lora;
mod media;
#[cfg(test)]
mod media_tests;
mod mesh;
mod model;
mod music;
mod profiles;
mod reflection;
mod segment;
mod server;
#[cfg(test)]
mod server_tests;
mod similarity;
mod sizes;
mod startup;
#[cfg(test)]
mod startup_tests;
mod switch;
#[cfg(test)]
mod switch_tests;
mod upscale;
mod video_upscale;
mod voice_design;

pub use adapters::{entry_problem, Adapter};
pub use backend::BackendConfig;
pub use background::{BackgroundConfig, BACKGROUND_LICENSE, BACKGROUND_MODEL};
pub use kv_cache::{KvCacheConfig, KvStrategy, KvType};
pub use logging::LoggingConfig;
pub use lora::LoraConfig;
#[cfg(test)]
pub use lora::LoraStyle;
#[cfg(test)]
pub use media::MossConfig;
pub use media::{
    MediaConfig, MediaKind, MediaModel, SfxConfig, SpeechConfig, VideoLimits, MOSS_MODEL, SFX_MODEL,
};
pub use mesh::MeshConfig;
#[cfg(test)]
pub use mesh::TrellisConfig;
pub use model::{LoadConfig, ModelConfig, ModelDefinition};
pub use music::{AceConfig, MusicConfig, NotesConfig, StemsConfig, DEFAULT_GUIDANCE};
pub use profiles::ProfilesConfig;
pub use reflection::ReflectionConfig;
pub use segment::{SegmentConfig, SEGMENT_MODEL};
pub use server::{ApiKey, ServerConfig};
pub use similarity::SimilarityConfig;
#[cfg(test)]
pub use sizes::SizeLimits;
pub use sizes::{MAX_SIDE, MIN_SIDE};
#[cfg(test)]
pub use startup::Candidate;
pub use startup::{missing_file, plan, Skipped, StartupPlan, StartupReport};
pub use switch::{apply_definition, apply_load_request};
pub use upscale::{KandinskyConfig, UpscaleConfig, WinkyConfig};
pub use video_upscale::VideoUpscaleConfig;
pub use voice_design::VoiceDesignConfig;

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Top-level application configuration.
///
/// Loaded from `config.toml` via [`load_from_file`], then refined by
/// [`AppConfig::apply_cli_overrides`] before use.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AppConfig {
    /// HTTP server settings.
    #[serde(default)]
    pub server: ServerConfig,
    /// Model loading and inference settings.
    #[serde(default)]
    pub model: ModelConfig,
    /// KV cache compression settings.
    #[serde(default)]
    pub kv_cache: KvCacheConfig,
    /// llama-server subprocess backend settings.
    #[serde(default)]
    pub backend: BackendConfig,
    /// Named model registry (`[[models]]` in TOML).
    ///
    /// Agents select a model by sending its `name` as the OpenAI `model` field.
    /// Absent → empty list (server uses `[model] model_path` directly).
    #[serde(default)]
    pub models: Vec<ModelDefinition>,
    /// Log file output and retention settings.
    #[serde(default)]
    pub logging: LoggingConfig,
    /// Image generation. Absent → image requests are refused.
    #[serde(default)]
    pub media: MediaConfig,
    /// Model profiles served to apps that choose a model.
    #[serde(default)]
    pub profiles: ProfilesConfig,
}

impl AppConfig {
    /// Messages about settings in the file that no longer do anything.
    pub fn deprecation_warnings(&self) -> Vec<&'static str> {
        let mut warnings = Vec::new();
        if self.server.removed_request_timeout_secs.is_some() {
            warnings.push(
                "[server] request_timeout_secs is no longer used (there is no request time \
                 limit); delete it from the config file",
            );
        }
        warnings
    }

    /// `true` when `other` would run the model exactly as `self` does.
    pub fn same_settings(&self, other: &Self) -> bool {
        match (serde_json::to_value(self), serde_json::to_value(other)) {
            (Ok(mine), Ok(theirs)) => mine == theirs,
            _ => false,
        }
    }

    /// Override config values with any fields that were explicitly set on the CLI.
    pub fn apply_cli_overrides(&mut self, overrides: &CliOverrides) {
        if let Some(ref p) = overrides.model_path {
            self.model.model_path = p.clone();
        }
        if let Some(port) = overrides.port {
            self.server.port = port;
        }
        if let Some(ctx) = overrides.context_size {
            self.model.context_size = ctx;
        }
        if let Some(layers) = overrides.n_gpu_layers {
            self.model.n_gpu_layers = layers;
        }
        if let Some(type_k) = overrides.kv_type_k {
            self.kv_cache.type_k = type_k;
        }
        if let Some(type_v) = overrides.kv_type_v {
            self.kv_cache.type_v = type_v;
        }
    }
}

/// CLI-supplied values that override the corresponding `config.toml` settings.
///
/// All fields are `Option` — only `Some` fields overwrite the loaded config.
#[derive(Debug, Default)]
pub struct CliOverrides {
    /// Override `[model] model_path`.
    pub model_path: Option<std::path::PathBuf>,
    /// Override `[server] port`.
    pub port: Option<u16>,
    /// Override `[model] context_size`.
    pub context_size: Option<u32>,
    /// Override `[model] n_gpu_layers`.
    pub n_gpu_layers: Option<i32>,
    /// Override `[kv_cache] type_k`.
    pub kv_type_k: Option<KvType>,
    /// Override `[kv_cache] type_v`.
    pub kv_type_v: Option<KvType>,
}

/// Load [`AppConfig`] from a TOML file at `path`.
///
/// Missing TOML sections fall back to their [`Default`] implementations.
/// Returns an error if the file cannot be read or contains invalid TOML.
pub fn load_from_file(path: &Path) -> Result<AppConfig> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read config file: {}", path.display()))?;
    let config: AppConfig = toml::from_str(&raw)
        .with_context(|| format!("invalid TOML in config file: {}", path.display()))?;
    if let Err(problem) = config.media.check() {
        anyhow::bail!("invalid [media] settings in {}: {problem}", path.display());
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../config.example.toml");

    /// Dotted paths of every key in `value`, descending into tables.
    fn key_paths(prefix: &str, value: &toml::Value, out: &mut Vec<String>) {
        if let toml::Value::Table(table) = value {
            for (key, child) in table {
                let path = format!("{prefix}.{key}");
                out.push(path.clone());
                key_paths(&path, child, out);
            }
        }
    }

    #[test]
    fn example_config_loads() {
        let config: AppConfig = toml::from_str(EXAMPLE).expect("example config must parse");

        assert_eq!(config.server.port, 7432);
        assert_eq!(config.backend.internal_port, 7433);
        assert_eq!(config.model.context_size, 32768);
        assert_eq!(config.kv_cache.strategy, KvStrategy::LlamaNative);
    }

    /// Unknown keys are ignored when loading, so a misspelled example key would
    /// go unnoticed. Every example key must survive a round trip.
    #[test]
    fn example_config_has_no_unknown_keys() {
        let config: AppConfig = toml::from_str(EXAMPLE).expect("example config must parse");
        let written: toml::Value = toml::from_str(EXAMPLE).expect("example must be TOML");
        let known = toml::Value::try_from(config).expect("config must serialize");

        let (mut written_paths, mut known_paths) = (Vec::new(), Vec::new());
        key_paths("", &written, &mut written_paths);
        key_paths("", &known, &mut known_paths);

        let unknown: Vec<_> = written_paths
            .iter()
            .filter(|path| !known_paths.contains(path))
            .collect();
        assert!(unknown.is_empty(), "unknown example keys: {unknown:?}");
    }

    #[test]
    fn removed_request_timeout_still_loads_and_is_reported() {
        let config: AppConfig = toml::from_str(
            "[server]
host = \"127.0.0.1\"
port = 7432
max_concurrent_requests = 4
             request_timeout_secs = 300
",
        )
        .expect("old config must still load");

        let warnings = config.deprecation_warnings();

        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("request_timeout_secs"));
    }

    #[test]
    fn current_config_has_no_deprecation_warnings() {
        let config: AppConfig = toml::from_str(EXAMPLE).expect("example config must parse");

        assert!(config.deprecation_warnings().is_empty());
    }

    #[test]
    fn removed_backend_variant_is_a_clear_error() {
        let toml = "[backend]\nvariant = \"turbo_quant\"\nbinary_path = \"llama-server\"\n";

        let message = toml::from_str::<AppConfig>(toml).unwrap_err().to_string();

        assert!(message.contains("turbo_quant"), "{message}");
        assert!(message.contains("llama_server"), "{message}");
    }

    #[test]
    fn removed_kv_strategy_is_a_clear_error() {
        let toml = "[kv_cache]\nstrategy = \"turbo_quant\"\n";

        let message = toml::from_str::<AppConfig>(toml).unwrap_err().to_string();

        assert!(message.contains("turbo_quant"), "{message}");
        assert!(message.contains("llama_native"), "{message}");
    }
}
