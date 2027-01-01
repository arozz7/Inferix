use serde_json::{json, Value};

use super::catalog::{build, parse_smi, GpuMemory};
use crate::config::{
    KandinskyConfig, MediaConfig, MediaKind, MediaModel, MossConfig, MusicConfig, NotesConfig,
    ReflectionConfig, SfxConfig, SpeechConfig, VoiceDesignConfig, WinkyConfig,
};

fn images() -> MediaConfig {
    MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    }
}

fn kokoro() -> SpeechConfig {
    SpeechConfig {
        program: Some("tts".into()),
        model_dir: Some("kokoro".into()),
        ..SpeechConfig::default()
    }
}

fn ids(catalog: &Value) -> Vec<(String, String)> {
    catalog["available_models"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|m| {
            (
                m["id"].as_str().unwrap().into(),
                m["type"].as_str().unwrap().into(),
            )
        })
        .collect()
}

#[test]
fn nothing_configured_lists_nothing() {
    let catalog = build(&MediaConfig::default(), None, None);

    assert_eq!(catalog["available_models"], json!([]));
    assert_eq!(catalog["loaded_model"], Value::Null);
}

#[test]
fn image_models_can_edit() {
    let catalog = build(&images(), None, None);

    assert_eq!(
        catalog["available_models"],
        json!([{
            "id": "klein", "type": "image", "supports_edit": true, "supports_tileable": true,
            "sizes": {"min_side": 64, "max_side": 2048},
        }])
    );
}

#[test]
fn an_image_model_lists_the_sizes_it_is_set_up_for() {
    let mut media = images();
    media.models[0].sizes = crate::config::SizeLimits {
        min_side: Some(256),
        max_side: Some(1536),
        step: Some(16),
        presets: vec!["1024x1024".into(), "768x1344".into()],
        ..crate::config::SizeLimits::default()
    };

    let catalog = build(&media, None, None);

    assert_eq!(
        catalog["available_models"][0]["sizes"],
        json!({
            "min_side": 256, "max_side": 1536, "step": 16,
            "presets": ["1024x1024", "768x1344"],
        })
    );
}

#[test]
fn kandinsky_is_listed_as_an_upscaler_that_needs_the_gpu() {
    let mut media = images();
    media.upscale.kandinsky = KandinskyConfig {
        python: Some("python".into()),
        code_dir: Some("code".into()),
        model_dir: Some("weights".into()),
        ..KandinskyConfig::default()
    };
    let catalog = build(&media, None, None);

    let listed = ids(&catalog);
    assert!(listed.contains(&("kandinsky-imagesr".into(), "upscale".into())));
    let entry = &catalog["available_models"][1];
    assert_eq!(entry["devices"], json!(["gpu"]));
    assert_eq!(entry["creativity"]["default"], 4);
}

#[test]
fn windowseat_is_listed_when_it_and_an_image_model_are_set_up() {
    let mut media = images();
    media.reflection = ReflectionConfig {
        python: Some("python".into()),
        code_dir: Some("code".into()),
        model_dir: Some("weights".into()),
        ..ReflectionConfig::default()
    };
    let catalog = build(&media, None, None);

    assert!(ids(&catalog).contains(&("windowseat".into(), "reflection-removal".into())));
    assert_eq!(catalog["available_models"][1]["license"], "Apache-2.0");
    media.models.clear();
    assert_eq!(build(&media, None, None)["available_models"], json!([]));
}

#[test]
fn qwen3_tts_is_listed_with_its_languages_when_set_up() {
    let mut media = images();
    media.voice_design = VoiceDesignConfig {
        python: Some("python".into()),
        model_dir: Some("weights".into()),
        ..VoiceDesignConfig::default()
    };
    let catalog = build(&media, None, None);

    assert!(ids(&catalog).contains(&("qwen3-tts".into(), "voice-design".into())));
    let entry = &catalog["available_models"][1];
    assert!(entry["languages"]
        .as_array()
        .unwrap()
        .contains(&json!("Spanish")));
    assert_eq!(entry["license"], "Apache-2.0");
}

#[test]
fn an_image_program_without_models_lists_none() {
    let media = MediaConfig {
        models: Vec::new(),
        ..images()
    };

    assert_eq!(build(&media, None, None)["available_models"], json!([]));
}

#[test]
fn kokoro_lists_its_voices_and_cannot_edit() {
    let media = MediaConfig {
        speech: kokoro(),
        ..MediaConfig::default()
    };

    let catalog = build(&media, None, None);

    let model = &catalog["available_models"][0];
    assert_eq!(
        (model["id"].as_str(), model["type"].as_str()),
        (Some("kokoro-82m"), Some("tts"))
    );
    assert_eq!(model["supports_edit"], false);
    let voices = model["voices"].as_array().unwrap();
    assert_eq!(voices.len(), 49);
    assert!(voices.contains(&json!("af_heart")));
    assert!(!voices.contains(&json!("jf_alpha")));
}

#[test]
fn cloned_voice_models_list_the_clips() {
    let folder = std::env::temp_dir().join(format!("inferix-catalog-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["old-man.wav", "child.wav", "notes.txt"] {
        std::fs::write(folder.join(name), b"").unwrap();
    }
    let media = MediaConfig {
        speech: SpeechConfig {
            program: Some("tts".into()),
            voices_dir: Some(folder.clone()),
            pocket_dir: Some("pocket".into()),
            ..SpeechConfig::default()
        },
        ..MediaConfig::default()
    };

    let catalog = build(&media, None, None);
    std::fs::remove_dir_all(&folder).unwrap();

    assert_eq!(
        ids(&catalog),
        [("pocket-tts".to_string(), "tts".to_string())]
    );
    assert_eq!(
        catalog["available_models"][0]["voices"],
        json!(["child", "old-man"])
    );
}

#[test]
fn sound_effects_are_listed_when_configured() {
    let media = MediaConfig {
        sfx: SfxConfig {
            python: Some("py".into()),
            model_dir: Some("m".into()),
            ..SfxConfig::default()
        },
        ..MediaConfig::default()
    };

    assert_eq!(
        ids(&build(&media, None, None)),
        [
            ("stable-audio-open".to_string(), "music".to_string()),
            ("stable-audio-open".to_string(), "sfx".to_string()),
        ]
    );
}

#[test]
fn the_loaded_model_and_gpu_memory_are_reported() {
    let memory = GpuMemory {
        used_mb: 3963,
        total_mb: 16376,
    };

    let catalog = build(&images(), Some("klein".into()), Some(memory));

    assert_eq!(catalog["loaded_model"], "klein");
    assert_eq!(catalog["device"], "cuda");
    assert_eq!(catalog["vram_used_mb"], 3963);
    assert_eq!(catalog["vram_total_mb"], 16376);
}

#[test]
fn without_gpu_readings_the_device_is_cpu_and_memory_is_null() {
    let catalog = build(&images(), None, None);

    assert_eq!(catalog["device"], "cpu");
    assert_eq!(catalog["vram_used_mb"], Value::Null);
    assert_eq!(catalog["vram_total_mb"], Value::Null);
}

#[test]
fn nvidia_smi_output_is_read_for_the_first_card() {
    let memory = parse_smi("3963, 16376\n1200, 6144\n").expect("a reading");

    assert_eq!((memory.used_mb, memory.total_mb), (3963, 16376));
}

#[test]
fn unreadable_nvidia_smi_output_gives_nothing() {
    for text in ["", "\n", "N/A, N/A", "12", "a, b", "No devices were found"] {
        assert!(parse_smi(text).is_none(), "{text:?}");
    }
}

#[test]
fn moss_is_listed_beside_stable_audio_when_both_are_set_up() {
    let media = MediaConfig {
        sfx: SfxConfig {
            python: Some("py".into()),
            model_dir: Some("m".into()),
            moss: MossConfig {
                python: Some("py2".into()),
                model_dir: Some("m2".into()),
                code_dir: Some("c2".into()),
                ..MossConfig::default()
            },
            ..SfxConfig::default()
        },
        ..MediaConfig::default()
    };

    assert_eq!(
        ids(&build(&media, None, None)),
        [
            ("stable-audio-open".to_string(), "music".to_string()),
            ("stable-audio-open".to_string(), "sfx".to_string()),
            ("moss-soundeffect-v2".to_string(), "sfx".to_string()),
        ]
    );
}

#[test]
fn video_models_are_listed_with_their_limits_and_no_paths() {
    let media = MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![
            MediaModel {
                name: "klein".into(),
                ..MediaModel::default()
            },
            MediaModel {
                name: "ltx".into(),
                kind: MediaKind::Video,
                args: vec!["--diffusion-model".into(), "J:/secret/ltx.gguf".into()],
                ..MediaModel::default()
            },
        ],
        ..MediaConfig::default()
    };

    let catalog = build(&media, None, None);

    assert_eq!(
        catalog["available_models"],
        json!([
            {"id": "klein", "type": "image", "supports_edit": true, "supports_tileable": true,
             "sizes": {"min_side": 64, "max_side": 2048}},
            {"id": "ltx", "type": "video", "supports_edit": false, "max_frames": 97,
             "steps": {"default": 8, "max": 50},
             "min_frames": 9, "frame_step": 8, "frame_offset": 1, "image_input": true,
             "end_image_input": true, "max_ref_images": 0, "continue_clip": false,
             "max_pixels": 522_240, "default_size": "960x544", "default_frames": 97, "fps": 24,
             "output_formats": ["webm"]}
        ])
    );
    assert!(!catalog.to_string().contains("secret"));
}

#[test]
fn picture_similarity_is_listed_by_its_name() {
    let media = MediaConfig {
        similarity: crate::config::SimilarityConfig {
            python: Some("python".into()),
            model: Some("model.onnx".into()),
            ..crate::config::SimilarityConfig::default()
        },
        ..MediaConfig::default()
    };

    assert_eq!(
        build(&media, None, None)["available_models"],
        json!([{"id": "dinov3-vits16", "type": "similarity", "supports_edit": false}])
    );
}

#[test]
fn segmentation_is_listed_when_it_is_set_up() {
    assert!(ids(&build(&MediaConfig::default(), None, None)).is_empty());
    let media = MediaConfig {
        segment: crate::config::SegmentConfig {
            python: Some("python".into()),
            weights: Some("sam3".into()),
            ..crate::config::SegmentConfig::default()
        },
        ..MediaConfig::default()
    };

    let catalog = build(&media, None, None);

    assert_eq!(ids(&catalog), [("sam3".to_string(), "segment".to_string())]);
    let entry = &catalog["available_models"][0];
    assert_eq!(entry["license"], "SAM License");
    assert_eq!(entry["prompts"], json!(["name", "box", "point"]));
    assert_eq!(entry["outputs"], json!(["edit-mask", "matte", "json"]));
}

#[test]
fn background_removal_is_listed_when_it_is_set_up() {
    let media = MediaConfig {
        background: crate::config::BackgroundConfig {
            python: Some("python".into()),
            model: Some("model.onnx".into()),
            ..crate::config::BackgroundConfig::default()
        },
        ..MediaConfig::default()
    };

    let catalog = build(&media, None, None);

    assert_eq!(
        ids(&catalog),
        [(
            "birefnet-lite".to_string(),
            "background-removal".to_string()
        )]
    );
    let entry = &catalog["available_models"][0];
    assert_eq!(entry["license"], "MIT");
    assert_eq!(entry["devices"], json!(["cpu"]));
    assert_eq!(entry["segment_modes"], json!(["subject", "background"]));
}

#[test]
fn note_editing_lists_its_limits_rates_and_soundfonts() {
    let mut notes = NotesConfig {
        python: Some("python".into()),
        soundfont: Some("general.sf2".into()),
        ..NotesConfig::default()
    };
    notes.soundfonts.insert("retro".into(), "retro.sf2".into());
    let media = MediaConfig {
        ffmpeg_path: Some("ffmpeg".into()),
        music: MusicConfig {
            notes,
            ..MusicConfig::default()
        },
        ..MediaConfig::default()
    };

    let catalog = build(&media, None, None);

    let model = &catalog["available_models"][0];
    assert_eq!(model["type"], "notes");
    assert_eq!(model["soundfonts"], json!(["default", "retro"]));
    assert_eq!(
        model["sample_rates"],
        json!([22050, 24000, 32000, 44100, 48000])
    );
    assert_eq!(model["limits"]["max_notes"], 20_000);
    assert_eq!(model["limits"]["max_tracks"], 16);
    assert_eq!(model["limits"]["max_audio_seconds"], 600.0);
    assert_eq!(model["limits"]["max_midi_bytes"], 1_048_576);
    assert_eq!(model["limits"]["max_bend_semitones"], 12.0);
}

#[test]
fn winky_is_listed_twice_as_an_upscaler_on_the_processor() {
    let mut media = images();
    media.upscale.winky = WinkyConfig {
        python: Some("python".into()),
        code_dir: Some("winky".into()),
        ..WinkyConfig::default()
    };
    let catalog = build(&media, None, None);

    for id in ["winky-fast", "winky-detailed"] {
        let listed = catalog["available_models"].as_array().unwrap();
        let entry = listed.iter().find(|m| m["id"] == id).expect("listed");
        assert_eq!(entry["type"], "upscale");
        assert_eq!(entry["devices"], json!(["cpu"]));
        assert_eq!(entry["scales"], json!([2, 4]));
        assert_eq!(entry["license"], "Apache-2.0");
    }
}

#[test]
fn flash_is_listed_only_when_its_weights_are_set() {
    let mut media = images();
    media.upscale.kandinsky = KandinskyConfig {
        python: Some("python".into()),
        code_dir: Some("code".into()),
        model_dir: Some("weights".into()),
        ..KandinskyConfig::default()
    };
    let flash = ("kandinsky-imagesr-flash".into(), "upscale".into());
    assert!(!ids(&build(&media, None, None)).contains(&flash));

    media.upscale.kandinsky.flash_model_dir = Some("flash".into());
    let catalog = build(&media, None, None);
    assert!(ids(&catalog).contains(&flash));
}
