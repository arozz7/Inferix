//! Tests for [`super::startup`]: choosing the first model whose files are present.

use std::fs;
use std::path::{Path, PathBuf};

use super::startup::{missing_file, plan, StartupReport};
use super::{AppConfig, LoadConfig, ModelDefinition};

/// A folder of empty files that is removed when the test ends.
struct Files(PathBuf);

impl Files {
    fn new(tag: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("inferix-startup-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test folder");
        Self(dir)
    }

    /// Create an empty file and return its path.
    fn make(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, b"").expect("create test file");
        path
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(name: &str, path: &Path) -> ModelDefinition {
    ModelDefinition {
        name: name.into(),
        path: path.into(),
        ..ModelDefinition::default()
    }
}

fn with_drafter(mut def: ModelDefinition, drafter: &Path) -> ModelDefinition {
    def.load = Some(LoadConfig {
        draft_model: Some(drafter.into()),
        ..LoadConfig::default()
    });
    def
}

fn config(files: &Files, models: Vec<ModelDefinition>, list: &[&str]) -> AppConfig {
    let mut config = AppConfig::default();
    config.model.model_path = files.make("startup.gguf");
    config.backend.binary_path = files.make("server.exe");
    config.models = models;
    config.model.default_models = list.iter().map(|s| (*s).to_string()).collect();
    config
}

#[test]
fn without_a_list_startup_uses_the_model_section_unchecked() {
    let files = Files::new("nolist");
    let mut base = config(&files, vec![], &[]);
    base.model.model_path = files.path("not-there.gguf");

    let plan = plan(&base);

    assert_eq!(plan.wanted, None);
    assert_eq!(plan.candidates.len(), 1);
    assert_eq!(
        plan.candidates[0].config.model.model_path,
        files.path("not-there.gguf")
    );
    assert!(plan.skipped.is_empty());
}

#[test]
fn the_first_entry_wins_when_all_its_files_are_present() {
    let files = Files::new("first");
    let big = files.make("big.gguf");
    let small = files.make("small.gguf");
    let base = config(
        &files,
        vec![entry("big", &big), entry("small", &small)],
        &["big", "small"],
    );

    let plan = plan(&base);

    assert_eq!(plan.wanted.as_deref(), Some("big"));
    let names: Vec<_> = plan.candidates.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["big", "small"]);
    assert!(plan.skipped.is_empty());
}

#[test]
fn a_missing_model_file_falls_through_to_the_next_entry() {
    let files = Files::new("model");
    let small = files.make("small.gguf");
    let base = config(
        &files,
        vec![
            entry("big", &files.path("big.gguf")),
            entry("small", &small),
        ],
        &["big", "small"],
    );

    let plan = plan(&base);

    assert_eq!(plan.candidates[0].name, "small");
    assert_eq!(plan.skipped.len(), 1);
    assert_eq!(plan.skipped[0].model, "big");
    assert_eq!(plan.skipped[0].reason, "model file big.gguf not found");
}

#[test]
fn a_missing_drafter_skips_the_entry_and_names_the_file() {
    let files = Files::new("drafter");
    let model = files.make("model.gguf");
    let fast = with_drafter(entry("fast", &model), &files.path("drafter.gguf"));
    let plain = entry("plain", &model);
    let base = config(&files, vec![fast, plain], &["fast", "plain"]);

    let plan = plan(&base);

    assert_eq!(plan.candidates[0].name, "plain");
    assert_eq!(
        plan.skipped[0].reason,
        "drafter file drafter.gguf not found"
    );
}

#[test]
fn a_missing_projector_and_a_missing_program_are_reported() {
    let files = Files::new("others");
    let mut with_projector = entry("vision", &files.make("v.gguf"));
    with_projector.mmproj_path = Some(files.path("proj.gguf"));
    let mut with_binary = entry("custom", &files.make("c.gguf"));
    with_binary.binary_path = Some(files.path("other-server.exe"));
    let base = config(
        &files,
        vec![with_projector, with_binary],
        &["vision", "custom"],
    );

    let plan = plan(&base);

    assert!(plan.candidates.is_empty());
    assert_eq!(plan.skipped[0].reason, "projector file proj.gguf not found");
    assert_eq!(
        plan.skipped[1].reason,
        "llama-server program other-server.exe not found"
    );
}

#[test]
fn a_missing_shard_of_a_split_model_is_found() {
    let files = Files::new("shards");
    let first = files.make("split-00001-of-00003.gguf");
    files.make("split-00002-of-00003.gguf");

    let mut config = AppConfig::default();
    config.model.model_path = first;
    config.backend.binary_path = files.make("server.exe");

    assert_eq!(
        missing_file(&config).as_deref(),
        Some("model file split-00003-of-00003.gguf not found")
    );
}

#[test]
fn a_name_not_in_the_registry_is_skipped_with_a_reason() {
    let files = Files::new("unknown");
    let base = config(&files, vec![], &["ghost"]);

    let plan = plan(&base);

    assert!(plan.candidates.is_empty());
    assert_eq!(plan.skipped[0].reason, "not listed in [[models]]");
}

#[test]
fn a_single_default_model_counts_as_a_list_of_one() {
    let files = Files::new("single");
    let model = files.make("m.gguf");
    let mut base = config(&files, vec![entry("only", &model)], &[]);
    base.model.default_model = Some("only".into());

    let plan = plan(&base);

    assert_eq!(plan.wanted.as_deref(), Some("only"));
    assert_eq!(plan.candidates[0].name, "only");
}

#[test]
fn the_header_names_what_was_wanted_what_runs_and_why() {
    let report = StartupReport {
        wanted: Some("big".into()),
        loaded: "small".into(),
        skipped: vec![super::Skipped {
            model: "big".into(),
            reason: "drafter file d.gguf not found".into(),
        }],
        loaded_path: PathBuf::new(),
    };

    assert!(report.fell_back());
    assert_eq!(
        report.header_value().as_deref(),
        Some("wanted=big; using=small; reason=drafter file d.gguf not found")
    );
}

#[test]
fn no_header_when_the_first_choice_runs() {
    let report = StartupReport {
        wanted: Some("big".into()),
        loaded: "big".into(),
        skipped: vec![],
        loaded_path: PathBuf::new(),
    };

    assert!(!report.fell_back());
    assert_eq!(report.header_value(), None);
}
