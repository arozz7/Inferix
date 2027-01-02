use std::path::PathBuf;

use super::{apply_definition, apply_load_request, entry_problem, AppConfig, ModelDefinition};

/// A folder of its own, removed when the test ends.
struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("inferix-adapters-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A base entry and an add-on entry on top of it, with both files on disk.
fn config(dir: &std::path::Path) -> AppConfig {
    let file = |name: &str| {
        let path = dir.join(name);
        std::fs::write(&path, b"x").unwrap();
        path
    };
    let mut config = AppConfig::default();
    config.backend.binary_path = "llama-server".into();
    let stock = ModelDefinition {
        name: "stock".into(),
        path: file("stock.gguf"),
        context_size: Some(4096),
        ..ModelDefinition::default()
    };
    let cyber = ModelDefinition {
        name: "Cyber".into(),
        path: stock.path.clone(),
        base: Some("STOCK".into()),
        adapter: Some(file("cyber.gguf")),
        ..ModelDefinition::default()
    };
    let other = ModelDefinition {
        name: "other".into(),
        path: file("other.gguf"),
        ..ModelDefinition::default()
    };
    config.models = vec![stock, cyber, other];
    config
}

#[test]
fn a_base_and_its_add_on_run_with_the_same_settings() {
    let dir = Dir::new("same");
    let base = config(dir.path());

    let stock = apply_definition(&base, &base.models[0]);
    let cyber = apply_definition(&base, &base.models[1]);

    assert!(stock.same_settings(&cyber));
    assert_eq!(cyber.model.context_size, 4096);
    assert_eq!(stock.model.adapters.len(), 1);
    assert_eq!(stock.model.adapters[0].name, "Cyber");
}

#[test]
fn another_model_gets_no_add_on() {
    let dir = Dir::new("other");
    let base = config(dir.path());

    let other = apply_definition(&base, &base.models[2]);

    assert!(other.model.adapters.is_empty());
}

#[test]
fn a_missing_add_on_file_does_not_take_the_base_down() {
    let dir = Dir::new("missing");
    let mut base = config(dir.path());
    base.models[1].adapter = Some(PathBuf::from("/nowhere/cyber.gguf"));

    assert_eq!(entry_problem(&base, &base.models[0]), None);
    assert!(apply_definition(&base, &base.models[0])
        .model
        .adapters
        .is_empty());
    let why = entry_problem(&base, &base.models[1]).unwrap();
    assert!(why.contains("cyber.gguf"), "{why}");
}

#[test]
fn a_badly_written_add_on_entry_says_why() {
    let dir = Dir::new("bad");
    let good = config(dir.path());
    type Change = fn(&mut ModelDefinition);
    let cases: [(Change, &str); 5] = [
        (|d| d.base = Some("nobody".into()), "nobody"),
        (|d| d.base = Some("Cyber".into()), "Cyber"),
        (|d| d.adapter = None, "adapter"),
        (|d| d.path = "/elsewhere.gguf".into(), "path"),
        (|d| d.context_size = Some(1), "settings"),
    ];

    for (change, expected) in cases {
        let mut base = good.clone();
        change(&mut base.models[1]);

        let why = entry_problem(&base, &base.models[1]).unwrap_or_default();

        assert!(why.contains(expected), "{expected}: {why}");
    }
}

#[test]
fn loading_by_path_uses_the_base_entry() {
    let dir = Dir::new("path");
    let mut base = config(dir.path());
    base.models.swap(0, 1);

    let loaded = apply_load_request(&base, base.models[1].path.clone(), None, None);

    assert_eq!(loaded.model.context_size, 4096);
}

#[test]
fn an_add_on_has_full_strength_unless_the_entry_says_otherwise() {
    let dir = Dir::new("scale");
    let mut base = config(dir.path());
    let scale = |c: &AppConfig| apply_definition(c, &c.models[0]).model.adapters[0].scale;

    assert_eq!(scale(&base), 1.0);
    base.models[1].adapter_scale = Some(1.1);

    assert_eq!(entry_problem(&base, &base.models[1]), None);
    assert_eq!(scale(&base), 1.1);
}

#[test]
fn a_strength_that_cannot_work_is_refused() {
    let dir = Dir::new("scale-bad");
    let good = config(dir.path());

    for scale in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut base = good.clone();
        base.models[1].adapter_scale = Some(scale);

        let why = entry_problem(&base, &base.models[1]).unwrap_or_default();

        assert!(why.contains("adapter_scale"), "{scale}: {why}");
        assert!(apply_definition(&base, &base.models[0])
            .model
            .adapters
            .is_empty());
    }
}
