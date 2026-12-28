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

fn check_video(settings: &str) -> Result<(), String> {
    parse(&format!(
        "{settings}\n[[models]]\nname = \"h3\"\nkind = \"video\"\n"
    ))
    .check()
}

#[test]
fn a_video_model_has_ltx_frame_counts_and_takes_a_picture_unless_it_says_otherwise() {
    let video = parse("[[models]]\nname = \"ltx\"\nkind = \"video\"\n").models[0]
        .video
        .clone();

    assert_eq!(
        (video.frame_step, video.frame_offset, video.min_frames),
        (8, 1, 9)
    );
    assert!(video.image_input);
    assert!(video.end_image_input);
    assert_eq!(video.max_ref_images, 0);
}

#[test]
fn a_video_model_can_be_set_to_take_reference_pictures() {
    let toml = "[[models]]\nname = \"r\"\nkind = \"video\"\n[models.video]\nmax_ref_images = 4\n";

    assert_eq!(parse(toml).models[0].video.max_ref_images, 4);
}

#[test]
fn the_default_video_limits_pass_the_check() {
    assert_eq!(check_video(""), Ok(()));
}

#[test]
fn default_frames_that_break_the_models_own_rule_are_refused_at_startup() {
    let media = parse(
        "[[models]]\nname = \"h3\"\nkind = \"video\"\n[models.video]\nframe_step = 17\nframe_offset = 5\nmin_frames = 22\n",
    );

    let message = media.check().unwrap_err();

    assert!(
        message.contains("h3") && message.contains("default_frames"),
        "{message}"
    );
}

#[test]
fn default_frames_over_the_limit_and_a_step_of_zero_are_refused_at_startup() {
    let over =
        parse("[[models]]\nname = \"v\"\nkind = \"video\"\n[models.video]\nmax_frames = 49\n");
    assert!(over.check().unwrap_err().contains("max_frames"));

    let zero =
        parse("[[models]]\nname = \"v\"\nkind = \"video\"\n[models.video]\nframe_step = 0\n");
    assert!(zero.check().unwrap_err().contains("frame_step"));
}

#[test]
fn a_model_that_makes_sound_needs_ffmpeg() {
    let model = "[[models]]\nname = \"h3\"\nkind = \"video\"\nargs = [\"--audio-vae\", \"a.safetensors\"]\n";

    assert!(parse(model).check().unwrap_err().contains("ffmpeg_path"));
    assert_eq!(
        parse(&format!("ffmpeg_path = \"ffmpeg\"\n{model}")).check(),
        Ok(())
    );
}

fn with_schedules(steps: u32, schedules: &str) -> Result<(), String> {
    parse(&format!(
        "[[models]]\nname = \"fast\"\nkind = \"video\"\n[models.video]\nsteps = {steps}\n[models.video.sigmas]\n{schedules}\n"
    ))
    .check()
}

#[test]
fn schedules_that_fit_their_steps_pass() {
    assert_eq!(with_schedules(2, "\"2\" = [1.0, 0.4, 0.0]"), Ok(()));
}

#[test]
fn a_schedule_of_the_wrong_length_is_refused_at_startup() {
    let message = with_schedules(2, "\"2\" = [1.0, 0.0]").unwrap_err();
    assert!(message.contains("needs 3 values"), "{message}");
}

#[test]
fn a_schedule_key_that_is_not_a_number_is_refused_at_startup() {
    let message = with_schedules(2, "fast = [1.0, 0.4, 0.0]").unwrap_err();
    assert!(message.contains("`fast`"), "{message}");
}

#[test]
fn default_steps_without_a_schedule_are_refused_at_startup() {
    let message = with_schedules(8, "\"2\" = [1.0, 0.4, 0.0]").unwrap_err();
    assert!(message.contains("steps = 8"), "{message}");
}

#[test]
fn a_model_without_a_sizes_table_offers_the_server_wide_limits() {
    let media = parse("[[models]]\nname = \"klein\"\n");

    let sizes = &media.models[0].sizes;

    assert_eq!(
        sizes.describe(),
        serde_json::json!({"min_side": 64, "max_side": 2048})
    );
    assert!(sizes.allows(64, 2048).is_ok());
}

#[test]
fn a_sizes_table_is_read_and_described() {
    let media = parse(
        "[[models]]\nname = \"klein\"\n[models.sizes]\nmin_side = 256\nmax_side = 1536\nstep = 16\n\
         max_pixels = 1048576\npresets = [\"1024x1024\", \"768x1344\"]\n",
    );

    assert_eq!(
        media.models[0].sizes.describe(),
        serde_json::json!({
            "min_side": 256, "max_side": 1536, "step": 16, "max_pixels": 1_048_576,
            "presets": ["1024x1024", "768x1344"],
        })
    );
    assert!(media.check().is_ok());
}

#[test]
fn a_size_outside_a_models_limits_is_refused_with_the_reason() {
    let media = parse(
        "[[models]]\nname = \"klein\"\n[models.sizes]\nmin_side = 256\nmax_side = 1536\nstep = 16\n\
         max_pixels = 1048576\n",
    );
    let sizes = &media.models[0].sizes;

    assert!(sizes.allows(1024, 1024).is_ok());
    assert!(sizes.allows(768, 1344).is_ok());
    assert!(sizes
        .allows(128, 1024)
        .unwrap_err()
        .contains("from 256 to 1536"));
    assert!(sizes
        .allows(1024, 2048)
        .unwrap_err()
        .contains("from 256 to 1536"));
    assert!(sizes
        .allows(1000, 1024)
        .unwrap_err()
        .contains("multiples of 16"));
    assert!(sizes
        .allows(1536, 1024)
        .unwrap_err()
        .contains("1048576 pixels"));
}

#[test]
fn sizes_that_could_never_work_are_refused_at_startup() {
    for (table, word) in [
        ("min_side = 512\nmax_side = 256", "min_side"),
        ("step = 0", "step"),
        ("max_side = 4096", "max_side"),
        ("min_side = 8", "min_side"),
        ("presets = [\"big\"]", "big"),
        ("max_side = 512\npresets = [\"1024x1024\"]", "1024x1024"),
    ] {
        let media = parse(&format!(
            "[[models]]\nname = \"klein\"\n[models.sizes]\n{table}\n"
        ));

        let error = media.check().expect_err(table);

        assert!(error.contains(word) && error.contains("klein"), "{error}");
    }
}
