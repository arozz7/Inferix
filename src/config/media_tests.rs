use super::{MediaConfig, MediaKind};

fn parse(text: &str) -> MediaConfig {
    toml::from_str(text).expect("settings must parse")
}

#[test]
fn sound_effects_are_off_until_a_python_and_a_model_folder_are_named() {
    let media = parse("");

    assert!(!media.sfx.is_configured());
    let media = parse("[sfx]\npython = \"py\"\nmodel_dir = \"m\"\n");
    assert!(media.sfx.is_configured());
}

#[test]
fn sound_effect_settings_have_defaults() {
    let sfx = parse("[sfx]\npython = \"py\"\n").sfx;

    assert_eq!(sfx.internal_port, 7435);
    assert_eq!(sfx.default_steps, 100);
    assert_eq!(sfx.max_seconds, 47.0);
    assert_eq!(sfx.worker.to_string_lossy(), "scripts/sfx/sfx_worker.py");
}

#[test]
fn an_image_model_is_an_image_model_unless_it_says_otherwise() {
    let media = parse("[[models]]\nname = \"klein\"\n");

    assert_eq!(media.models[0].kind, MediaKind::Image);
}
