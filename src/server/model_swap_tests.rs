use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::bail;

use super::*;

fn config_for(model: &str) -> Arc<AppConfig> {
    let mut config = AppConfig::default();
    config.model.model_path = PathBuf::from(model);
    Arc::new(config)
}

/// A start function that fails for the listed models and records every model it was asked for.
struct FakeStart {
    failing: Vec<&'static str>,
    asked: Mutex<Vec<String>>,
}

impl FakeStart {
    fn new(failing: &[&'static str]) -> Self {
        Self {
            failing: failing.to_vec(),
            asked: Mutex::new(Vec::new()),
        }
    }

    async fn start(&self, config: Arc<AppConfig>) -> Result<String> {
        let model = config.model.model_path.display().to_string();
        self.asked.lock().unwrap().push(model.clone());
        if self.failing.contains(&model.as_str()) {
            bail!("{model} exited at once");
        }
        Ok(model)
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn a_new_model_that_starts_replaces_the_old_one() {
    let fake = FakeStart::new(&[]);
    let outcome = start_or_restore(config_for("new"), config_for("old"), |c| fake.start(c)).await;

    assert!(matches!(outcome, SwapOutcome::Switched(ref p) if p == "new"));
    assert_eq!(fake.asked(), ["new"]);
}

#[tokio::test]
async fn a_new_model_that_fails_brings_the_old_one_back() {
    let fake = FakeStart::new(&["new"]);
    let outcome = start_or_restore(config_for("new"), config_for("old"), |c| fake.start(c)).await;

    match outcome {
        SwapOutcome::Restored { process, error } => {
            assert_eq!(process, "old");
            assert!(error.to_string().contains("new exited at once"));
        }
        other => panic!("expected the old model back, got {other:?}"),
    }
    assert_eq!(fake.asked(), ["new", "old"]);
}

#[tokio::test]
async fn when_both_fail_the_error_names_both() {
    let fake = FakeStart::new(&["new", "old"]);
    let outcome = start_or_restore(config_for("new"), config_for("old"), |c| fake.start(c)).await;

    match outcome {
        SwapOutcome::Failed { error } => {
            let text = format!("{error:#}");
            assert!(text.contains("new exited at once"), "{text}");
            assert!(text.contains("old exited at once"), "{text}");
        }
        other => panic!("expected both to fail, got {other:?}"),
    }
}
