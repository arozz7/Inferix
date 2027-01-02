//! Builds the `llama-server` command line from the effective configuration.

use crate::config::AppConfig;

// ── CLI argument builder ──────────────────────────────────────────────────────

/// Build the llama-server CLI argument list from `config`.
pub(super) fn build_args(config: &AppConfig) -> Vec<String> {
    let m = &config.model;
    let b = &config.backend;

    let mut args: Vec<String> = Vec::new();

    // Core model and network flags.
    args.extend([
        "--model".into(),
        m.model_path.to_string_lossy().into_owned(),
    ]);
    args.extend(["--host".into(), "127.0.0.1".into()]);
    args.extend(["--port".into(), b.internal_port.to_string()]);

    // GPU flags.
    if !m.devices.is_empty() {
        args.extend(["--device".into(), m.devices.join(",")]);
    }
    args.extend(["--n-gpu-layers".into(), m.n_gpu_layers.to_string()]);
    if m.main_gpu >= 0 {
        args.extend(["--main-gpu".into(), m.main_gpu.to_string()]);
    }
    if !m.tensor_split.is_empty() && m.tensor_split != [1.0_f32] {
        let split: String = m
            .tensor_split
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(",");
        args.extend(["--tensor-split".into(), split]);
    } else if m.main_gpu >= 0 {
        // If a main GPU is specified but no split weights are given, restrict the model entirely to the main GPU.
        args.extend(["--split-mode".into(), "none".into()]);
    }

    // Context and batching.
    args.extend(["--ctx-size".into(), m.context_size.to_string()]);
    args.extend(["--batch-size".into(), m.batch_size.to_string()]);
    if let Some(ubatch) = m.ubatch_size {
        args.extend(["--ubatch-size".into(), ubatch.to_string()]);
    }
    args.extend(["--threads".into(), m.threads.to_string()]);

    // Optional mmproj (vision).
    if let Some(ref mmproj) = m.mmproj_path {
        args.extend(["--mmproj".into(), mmproj.to_string_lossy().into_owned()]);
    }

    // Add-ons, loaded switched off; each request says which of them apply.
    if !m.adapters.is_empty() {
        let files: Vec<String> = m
            .adapters
            .iter()
            .map(|adapter| adapter.path.to_string_lossy().into_owned())
            .collect();
        args.extend(["--lora".into(), files.join(",")]);
        args.push("--lora-init-without-apply".into());
    }

    // KV cache data types.
    args.extend([
        "--cache-type-k".into(),
        config.kv_cache.type_k.as_cli_str().into(),
    ]);
    args.extend([
        "--cache-type-v".into(),
        config.kv_cache.type_v.as_cli_str().into(),
    ]);

    // Prompt-cache RAM budget (llama-server's `--cache-ram`, host RAM used to
    // store slot checkpoints for fast prefix reuse — separate from the
    // active on-GPU KV cache). Left unset, llama-server applies its own
    // 8192 MiB default; set explicitly here once a value is configured so
    // it's a deliberate choice rather than a silent default.
    if let Some(mb) = config.kv_cache.memory_budget_mb {
        args.extend(["--cache-ram".into(), mb.to_string()]);
    }

    // Speculative decoding and chat-template flags. `[backend]` fields already
    // hold the effective per-model values — the caller merges `[models.load]`
    // overrides onto a cloned `BackendConfig` before starting the process, so
    // this function only ever reads one flat set of fields.
    if let Some(ref spec_type) = b.spec_type {
        args.extend(["--spec-type".into(), spec_type.clone()]);
        if let Some(n_max) = b.spec_draft_n_max {
            args.extend(["--spec-draft-n-max".into(), n_max.to_string()]);
        }
    }
    if let Some(ref draft_model) = b.draft_model {
        args.extend([
            "--spec-draft-model".into(),
            draft_model.to_string_lossy().into_owned(),
        ]);
    }
    if let Some(ref kwargs) = b.chat_template_kwargs {
        args.extend(["--chat-template-kwargs".into(), kwargs.to_string()]);
    }
    if let Some(preserve) = b.reasoning_preserve {
        args.push(
            if preserve {
                "--reasoning-preserve"
            } else {
                "--no-reasoning-preserve"
            }
            .into(),
        );
    }

    // User-supplied extra flags, minus any that a typed setting already sent.
    let mut typed: Vec<&str> = Vec::new();
    if !m.devices.is_empty() {
        typed.extend(["--device", "-dev"]);
    }
    if m.ubatch_size.is_some() {
        typed.extend(["--ubatch-size", "-ub"]);
    }
    args.extend(without_flags(&b.extra_flags, &typed));

    args
}

/// `flags` without each of `names` and the value that follows it.
fn without_flags(flags: &[String], names: &[&str]) -> Vec<String> {
    let mut kept = Vec::with_capacity(flags.len());
    let mut rest = flags.iter();
    while let Some(flag) = rest.next() {
        if names.contains(&flag.as_str()) {
            let value = rest.next();
            tracing::warn!(
                flag = %flag,
                value = ?value,
                "extra flag ignored because the typed setting replaces it"
            );
        } else {
            kept.push(flag.clone());
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BackendConfig, ModelConfig};
    use std::path::PathBuf;

    fn test_config() -> AppConfig {
        AppConfig {
            model: ModelConfig {
                model_path: PathBuf::from("/models/test.gguf"),
                n_gpu_layers: -1,
                main_gpu: 1,
                tensor_split: vec![16.0, 32.0],
                context_size: 8192,
                batch_size: 512,
                threads: 4,
                ..ModelConfig::default()
            },
            backend: BackendConfig {
                binary_path: PathBuf::from("llama-server"),
                internal_port: 7433,
                startup_timeout_secs: 30,
                restart_on_crash: true,
                extra_flags: vec!["--flash-attn".into()],
                ..BackendConfig::default()
            },
            ..AppConfig::default()
        }
    }

    #[test]
    fn cache_ram_flag_omitted_when_unset() {
        let cfg = test_config();
        let args = build_args(&cfg);
        assert!(!args.iter().any(|a| a == "--cache-ram"));
    }

    #[test]
    fn cache_ram_flag_included_when_set() {
        let mut cfg = test_config();
        cfg.kv_cache.memory_budget_mb = Some(4096);
        let args = build_args(&cfg);
        assert!(args.windows(2).any(|w| w == ["--cache-ram", "4096"]));
    }

    #[test]
    fn add_ons_are_loaded_switched_off() {
        let mut cfg = AppConfig::default();
        assert!(!build_args(&cfg).contains(&"--lora".to_string()));
        cfg.model.adapters = ["/a.gguf", "/b.gguf"]
            .map(|path| crate::config::Adapter {
                name: path.into(),
                path: path.into(),
                scale: 1.0,
            })
            .to_vec();

        let args = build_args(&cfg);

        let at = args.iter().position(|a| a == "--lora").unwrap();
        assert_eq!(args[at + 1], "/a.gguf,/b.gguf");
        assert!(args.contains(&"--lora-init-without-apply".to_string()));
    }

    #[test]
    fn build_args_includes_core_flags() {
        let cfg = test_config();
        let args = build_args(&cfg);
        assert!(args
            .windows(2)
            .any(|w| w == ["--model", "/models/test.gguf"]));
        assert!(args.windows(2).any(|w| w == ["--port", "7433"]));
        assert!(args.windows(2).any(|w| w == ["--n-gpu-layers", "-1"]));
        assert!(args.windows(2).any(|w| w == ["--ctx-size", "8192"]));
        assert!(args.windows(2).any(|w| w == ["--main-gpu", "1"]));
        assert!(args.windows(2).any(|w| w == ["--tensor-split", "16,32"]));
        assert!(args.iter().any(|a| a == "--flash-attn"));
    }

    #[test]
    fn kv_cache_type_flags_always_passed() {
        let args = build_args(&test_config());
        assert!(args.windows(2).any(|w| w == ["--cache-type-k", "f16"]));
        assert!(args.windows(2).any(|w| w == ["--cache-type-v", "f16"]));
    }

    #[test]
    fn spec_decoding_flags_omitted_when_unset() {
        let cfg = test_config();
        let args = build_args(&cfg);
        assert!(!args.iter().any(|a| a == "--spec-type"));
        assert!(!args.iter().any(|a| a == "--spec-draft-n-max"));
        assert!(!args.iter().any(|a| a == "--spec-draft-model"));
    }

    #[test]
    fn spec_decoding_flags_included_when_set() {
        let mut cfg = test_config();
        cfg.backend.spec_type = Some("draft-mtp".into());
        cfg.backend.spec_draft_n_max = Some(2);
        let args = build_args(&cfg);
        assert!(args.windows(2).any(|w| w == ["--spec-type", "draft-mtp"]));
        assert!(args.windows(2).any(|w| w == ["--spec-draft-n-max", "2"]));
    }

    #[test]
    fn draft_model_flag_included_when_set() {
        let mut cfg = test_config();
        cfg.backend.spec_type = Some("draft-dspark".into());
        cfg.backend.draft_model = Some(PathBuf::from("/models/dspark-drafter.gguf"));
        let args = build_args(&cfg);
        assert!(args
            .windows(2)
            .any(|w| w == ["--spec-draft-model", "/models/dspark-drafter.gguf"]));
    }

    #[test]
    fn chat_template_kwargs_serialized_as_json() {
        let mut cfg = test_config();
        cfg.backend.chat_template_kwargs = Some(serde_json::json!({"reasoning_effort": "medium"}));
        let args = build_args(&cfg);
        assert!(args.windows(2).any(
            |w| w[0] == "--chat-template-kwargs" && w[1] == r#"{"reasoning_effort":"medium"}"#
        ));
    }

    #[test]
    fn reasoning_preserve_true_adds_flag() {
        let mut cfg = test_config();
        cfg.backend.reasoning_preserve = Some(true);
        let args = build_args(&cfg);
        assert!(args.iter().any(|a| a == "--reasoning-preserve"));
        assert!(!args.iter().any(|a| a == "--no-reasoning-preserve"));
    }

    #[test]
    fn reasoning_preserve_false_adds_no_flag_variant() {
        let mut cfg = test_config();
        cfg.backend.reasoning_preserve = Some(false);
        let args = build_args(&cfg);
        assert!(args.iter().any(|a| a == "--no-reasoning-preserve"));
        assert!(!args.iter().any(|a| a == "--reasoning-preserve"));
    }

    #[test]
    fn reasoning_preserve_unset_omits_both_flags() {
        let cfg = test_config();
        let args = build_args(&cfg);
        assert!(!args.iter().any(|a| a == "--reasoning-preserve"));
        assert!(!args.iter().any(|a| a == "--no-reasoning-preserve"));
    }

    fn count(args: &[String], flag: &str) -> usize {
        args.iter().filter(|a| *a == flag).count()
    }

    #[test]
    fn ubatch_flag_appears_exactly_once() {
        let mut cfg = test_config();
        cfg.model.ubatch_size = Some(256);
        cfg.backend.extra_flags = ["--ubatch-size", "512", "-ub", "1024", "--parallel", "1"]
            .map(String::from)
            .to_vec();

        let args = build_args(&cfg);

        assert!(args.windows(2).any(|w| w == ["--ubatch-size", "256"]));
        assert_eq!(count(&args, "--ubatch-size") + count(&args, "-ub"), 1);
        assert!(args.windows(2).any(|w| w == ["--parallel", "1"]));
    }

    #[test]
    fn ubatch_in_extra_flags_is_kept_when_not_typed() {
        let mut cfg = test_config();
        cfg.backend.extra_flags = ["--ubatch-size", "512"].map(String::from).to_vec();

        let args = build_args(&cfg);

        assert!(args.windows(2).any(|w| w == ["--ubatch-size", "512"]));
    }

    #[test]
    fn two_gpu_config_sends_devices_and_split_without_main_gpu() {
        let mut cfg = test_config();
        cfg.model.main_gpu = -1;
        cfg.model.tensor_split = vec![1.0, 2.6];
        cfg.model.devices = vec!["Vulkan0".into(), "Vulkan1".into()];
        cfg.backend.extra_flags = ["--device", "Vulkan2"].map(String::from).to_vec();

        let args = build_args(&cfg);

        assert!(args
            .windows(2)
            .any(|w| w == ["--device", "Vulkan0,Vulkan1"]));
        assert!(args.windows(2).any(|w| w == ["--tensor-split", "1,2.6"]));
        assert_eq!(count(&args, "--device"), 1);
        assert_eq!(count(&args, "--main-gpu"), 0);
        assert_eq!(count(&args, "--split-mode"), 0);
    }

    #[test]
    fn device_flag_omitted_when_no_devices() {
        assert_eq!(count(&build_args(&test_config()), "--device"), 0);
    }

    #[test]
    fn no_main_gpu_when_negative() {
        let mut cfg = test_config();
        cfg.model.main_gpu = -1;
        let args = build_args(&cfg);
        assert!(!args.iter().any(|a| a == "--main-gpu"));
    }
}
