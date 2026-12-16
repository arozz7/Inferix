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

#[test]
fn moss_settings_have_defaults_and_it_is_off_until_all_three_paths_are_set() {
    let sfx = parse("[sfx.moss]\npython = \"py\"\n").sfx;

    assert!(!sfx.moss.is_ready());
    assert_eq!(sfx.moss.default_steps, 50);
    assert_eq!(sfx.moss.max_seconds, 30.0);
    assert_eq!(sfx.moss.latent_margin_seconds, 4.0);
    assert_eq!(sfx.moss.startup_timeout_secs, 600);
}

#[test]
fn a_video_model_has_the_limits_of_the_tested_setup_unless_it_sets_its_own() {
    let media = parse("[[models]]\nname = \"ltx\"\nkind = \"video\"\n");
    let model = &media.models[0];

    assert_eq!(model.kind, MediaKind::Video);
    assert_eq!(model.video.max_frames, 97);
    assert_eq!(model.video.max_pixels, 960 * 544);
    assert_eq!(
        (model.video.default_width, model.video.default_height),
        (960, 544)
    );
    assert_eq!((model.video.fps, model.video.steps), (24, 8));
}

#[test]
fn video_limits_can_be_set_one_at_a_time() {
    let media =
        parse("[[models]]\nname = \"ltx\"\nkind = \"video\"\n[models.video]\nmax_frames = 49\n");
    let video = &media.models[0].video;

    assert_eq!(video.max_frames, 49);
    assert_eq!(video.fps, 24);
}

#[test]
fn ogv_output_is_off_until_ffmpeg_is_named_and_quality_defaults_to_7() {
    let media = parse("");
    assert!(media.ffmpeg_path.is_none());
    assert_eq!(media.theora_quality, 7);

    let media = parse("ffmpeg_path = \"ffmpeg\"\ntheora_quality = 9\n");
    assert!(media.ffmpeg_path.is_some());
    assert_eq!(media.theora_quality, 9);
}
