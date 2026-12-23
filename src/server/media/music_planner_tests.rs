use super::music_planner::{Planner, Size};
use crate::config::AceConfig;

/// Settings whose weights folder holds the files named.
fn ace_with(files: &[&str]) -> (AceConfig, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("planner-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder).unwrap();
    for file in files {
        std::fs::write(folder.join(file), b"").unwrap();
    }
    let ace = AceConfig {
        bin_dir: Some(folder.clone()),
        model_dir: Some(folder.clone()),
        ..AceConfig::default()
    };
    (ace, folder)
}

#[test]
fn nothing_asked_means_the_large_planner_at_its_own_temperature() {
    let (ace, _) = ace_with(&["acestep-5Hz-lm-4B-Q8_0.gguf"]);
    let planner = Planner::parse(None, None, &ace).unwrap();
    assert!(planner.is_default());
    assert_eq!(planner.model(&ace), "acestep-5Hz-lm-4B-Q8_0.gguf");
}

#[test]
fn the_small_planner_is_offered_only_when_its_file_is_there() {
    let (ace, _) = ace_with(&["acestep-5Hz-lm-4B-Q8_0.gguf"]);
    let said = Planner::parse(Some("1.7b"), None, &ace).unwrap_err();
    assert!(said.contains("4b") && !said.contains("1.7b"), "{said}");
    let (ace, _) = ace_with(&[
        "acestep-5Hz-lm-4B-Q8_0.gguf",
        "acestep-5Hz-lm-1.7B-Q8_0.gguf",
    ]);
    let planner = Planner::parse(Some("1.7B"), None, &ace).unwrap();
    assert_eq!(planner.size, Size::Small);
    assert_eq!(planner.model(&ace), "acestep-5Hz-lm-1.7B-Q8_0.gguf");
    assert!(!planner.is_default());
}

#[test]
fn a_temperature_outside_the_range_is_refused() {
    let (ace, _) = ace_with(&["acestep-5Hz-lm-4B-Q8_0.gguf"]);
    for bad in [0.0, 0.05, 1.6, 5.0, f64::NAN] {
        assert!(Planner::parse(None, Some(bad), &ace).is_err(), "{bad}");
    }
    for good in [0.1, 0.85, 1.5] {
        assert!(Planner::parse(None, Some(good), &ace).is_ok(), "{good}");
    }
}

#[test]
fn a_temperature_goes_into_the_request_for_the_planner() {
    let (ace, _) = ace_with(&["acestep-5Hz-lm-4B-Q8_0.gguf"]);
    let mut request = serde_json::json!({"caption": "a"});
    Planner::parse(None, None, &ace)
        .unwrap()
        .add_to(&mut request);
    assert!(request.get("lm_temperature").is_none());
    Planner::parse(None, Some(0.5), &ace)
        .unwrap()
        .add_to(&mut request);
    assert_eq!(request["lm_temperature"], 0.5);
}
