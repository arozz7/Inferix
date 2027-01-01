//! What the media endpoints can do now: the models on offer, which one holds the GPU, and
//! how full the GPU is. Behind `GET /v1/media/models`.

use super::mesh::Generator;
use super::music::Engine;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::process::Command;

use super::kokoro_voices::offered;
use super::music_clip::{Mode, MAX_SECONDS};
use super::music_perform;
use super::music_planner;
use super::music_styles;
use super::notes_patch::{MAX_BEND, MAX_BENDS, MAX_NOTES, MAX_TRACKS};
use super::notes_process::{self, MAX_MIDI_BYTES};
use super::notes_rate;
use super::reflection;
use super::speech::{KOKORO, POCKET, ZIPVOICE};
use super::speech_voices as library;
use super::stems_process;
use super::upscale::Model as ImageUpscale;
use super::video_upscale::{self, Model as UpscaleModel};
use super::voice_design;
use crate::config::{MediaConfig, MediaModel, BACKGROUND_LICENSE, BACKGROUND_MODEL, SEGMENT_MODEL};

/// Longest wait for `nvidia-smi`.
const SMI_TIMEOUT: Duration = Duration::from_secs(5);

/// Memory of the first NVIDIA card, in MiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GpuMemory {
    pub used_mb: u64,
    pub total_mb: u64,
}

/// Read the first line of `nvidia-smi --query-gpu=memory.used,memory.total
/// --format=csv,noheader,nounits`.
pub(super) fn parse_smi(text: &str) -> Option<GpuMemory> {
    let (used, total) = text.lines().next()?.split_once(',')?;
    Some(GpuMemory {
        used_mb: used.trim().parse().ok()?,
        total_mb: total.trim().parse().ok()?,
    })
}

/// Ask `nvidia-smi` how full the first NVIDIA card is. `None` if it is not installed or
/// fails: this build reads no GPU statistics itself unless it was built with CUDA.
pub(crate) async fn gpu_memory() -> Option<GpuMemory> {
    let mut command = Command::new("nvidia-smi");
    command
        .args([
            "--query-gpu=memory.used,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(SMI_TIMEOUT, command.output())
        .await
        .ok()?
        .ok()?;
    output
        .status
        .success()
        .then(|| parse_smi(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
}

/// The answer to `GET /v1/media/models`.
pub(crate) fn build(
    media: &MediaConfig,
    loaded_model: Option<String>,
    memory: Option<GpuMemory>,
) -> Value {
    let mut models: Vec<Value> = Vec::new();
    if media.sd_server_path.is_some() {
        for model in media.image_models() {
            let loras: Vec<&str> = media
                .lora
                .styles
                .iter()
                .filter(|style| style.models.contains(&model.name))
                .map(|style| style.name.as_str())
                .collect();
            let mut entry = json!({
                "id": model.name, "type": "image",
                "supports_edit": true, "supports_tileable": true,
                "sizes": model.sizes.describe(),
            });
            if !loras.is_empty() {
                entry["loras"] = json!(loras);
            }
            models.push(entry);
        }
        for model in media.video_models() {
            models.push(video_entry(model, media));
        }
    }
    if media.upscale.is_configured() {
        let mut devices = vec!["cpu"];
        if media.is_configured() {
            devices.push("gpu");
        }
        models.push(json!({
            "id": ImageUpscale::ESRGAN_ID, "type": "upscale", "supports_edit": false,
            "scales": [2, 4], "devices": devices,
        }));
    }
    if media.is_configured() && media.ffmpeg_path.is_some() {
        for model in UpscaleModel::available(&media.video_upscale) {
            models.push(json!({
                "id": model.name(), "type": "video-upscale", "supports_edit": false,
                "license": video_upscale::LICENSE, "output_formats": ["webm", "ogv"],
                "max_seconds": video_upscale::MAX_SECONDS,
                "max_resolution": video_upscale::MAX_RESOLUTION,
            }));
        }
    }
    if media.reflection.is_configured() && media.is_configured() {
        models.push(json!({
            "id": reflection::MODEL_ID, "type": "reflection-removal", "supports_edit": false,
            "license": reflection::LICENSE,
        }));
    }
    if media.upscale.kandinsky.is_configured() && media.is_configured() {
        models.push(json!({
            "id": ImageUpscale::KANDINSKY_ID, "type": "upscale", "supports_edit": false,
            "license": "MIT", "scales": [2, 4], "devices": ["gpu"],
            "creativity": {"min": 0, "max": 8, "default": 4},
        }));
    }
    if media.upscale.kandinsky.flash_is_configured() && media.is_configured() {
        models.push(json!({
            "id": ImageUpscale::KANDINSKY_FLASH_ID, "type": "upscale", "supports_edit": false,
            "license": "MIT", "scales": [2, 4], "devices": ["gpu"],
            "creativity": {"min": 0, "max": 8, "default": 4},
        }));
    }
    if media.upscale.winky.is_configured() {
        for id in [ImageUpscale::WINKY_FAST_ID, ImageUpscale::WINKY_DETAILED_ID] {
            models.push(json!({
                "id": id, "type": "upscale", "supports_edit": false,
                "license": "Apache-2.0", "scales": [2, 4], "devices": ["cpu"],
            }));
        }
    }
    if media.segment.is_configured() {
        models.push(json!({
            "id": SEGMENT_MODEL, "type": "segment", "supports_edit": false,
            "license": "SAM License",
            "commercial_use": "yes, not for military, weapons or other uses it prohibits",
            "prompts": ["name", "box", "point"], "outputs": ["edit-mask", "matte", "json"],
        }));
    }
    if media.background.is_configured() {
        models.push(json!({
            "id": BACKGROUND_MODEL, "type": "background-removal", "supports_edit": false,
            "license": BACKGROUND_LICENSE, "devices": ["cpu"],
            "segment_modes": ["subject", "background"],
        }));
    }
    if media.similarity.is_configured() {
        models.push(json!({
            "id": media.similarity.name, "type": "similarity", "supports_edit": false,
        }));
    }
    if media.mesh.is_configured() && media.is_configured() {
        for generator in Generator::available(&media.mesh) {
            models.push(json!({
                "id": generator.name(), "type": "3d", "supports_edit": false,
                "output_formats": ["glb"],
            }));
        }
    }
    for engine in Engine::available(media) {
        let seconds = engine.seconds(media);
        let formats: &[&str] = if media.ffmpeg_path.is_some() {
            &["wav", "ogg"]
        } else {
            &["wav"]
        };
        models.push(json!({
            "id": engine.name(), "type": "music", "supports_edit": false,
            "license": engine.license(), "commercial_use": engine.commercial_use(),
            "min_seconds": seconds.start(), "max_seconds": seconds.end(),
            "lyrics": engine.takes_lyrics(), "output_formats": formats,
            // Whether `/v1/audio/perform` plays a guide track with this model.
            "perform": engine == Engine::AceXl && music_perform::is_offered(media),
            "modes": engine.modes(media).iter().map(|mode| mode.name()).collect::<Vec<_>>(),
            "max_loop_seconds": engine.loop_seconds(media).map(|range| *range.end()),
            "styles": music_styles::listing(),
            "planners": if engine.takes_lyrics() {
                music_planner::Size::available(&media.music.ace)
                    .iter()
                    .map(|size| size.name())
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            },
            "controls": if engine.takes_lyrics() {
                let mut controls = vec!["bpm", "time_signature", "keyscale", "planner", "temperature"];
                // The 50-step schedule is the SFT model's, and what `add` and `accompany` use.
                if engine == Engine::AceXlSft || engine.modes(media).contains(&Mode::Add) {
                    controls.push("guidance");
                }
                json!(controls)
            } else {
                json!([])
            },
        }));
    }
    if media.music.stems.is_configured() && media.ffmpeg_path.is_some() {
        models.push(json!({
            "id": stems_process::MODEL, "type": "stems", "supports_edit": false,
            "license": stems_process::LICENSE, "stems": stems_process::STEMS,
            "output_formats": ["wav", "ogg"],
        }));
    }
    if media.music.notes.is_configured() && media.ffmpeg_path.is_some() {
        models.push(json!({
            "id": notes_process::MODEL, "type": "notes", "supports_edit": true,
            "license": notes_process::LICENSE, "parts": notes_process::PARTS,
            "output_formats": ["wav", "ogg"],
            "sample_rates": notes_rate::RATES,
            "soundfonts": media.music.notes.soundfont_names(),
            "limits": notes_limits(),
        }));
    }
    let speech = &media.speech;
    let clips = speech
        .voices_dir
        .as_deref()
        .map(library::names)
        .unwrap_or_default();
    if speech.kokoro_ready() {
        let voices: Vec<&str> = offered().collect();
        models.push(tts(KOKORO, json!(voices)));
    }
    if speech.zipvoice_ready() {
        models.push(tts(ZIPVOICE, json!(clips)));
    }
    if speech.pocket_ready() {
        models.push(tts(POCKET, json!(clips)));
    }
    if media.voice_design.is_configured() && media.is_configured() {
        models.push(json!({
            "id": voice_design::MODEL, "type": "voice-design", "supports_edit": false,
            "license": voice_design::LICENSE, "languages": voice_design::LANGUAGES,
            "voices": clips, "output_formats": ["wav"],
        }));
    }
    for id in media.sfx.models() {
        models.push(json!({"id": id, "type": "sfx", "supports_edit": false}));
    }

    json!({
        "device": if memory.is_some() { "cuda" } else { "cpu" },
        "vram_total_mb": memory.map(|m| m.total_mb),
        "vram_used_mb": memory.map(|m| m.used_mb),
        "loaded_model": loaded_model,
        "available_models": models,
    })
}

fn tts(id: &str, voices: Value) -> Value {
    json!({"id": id, "type": "tts", "supports_edit": false, "voices": voices})
}

/// A video model and what it can make. Nothing here names a file.
fn video_entry(model: &MediaModel, media: &MediaConfig) -> Value {
    let limits = &model.video;
    let mut steps = json!({"default": limits.steps});
    let choices = limits.step_choices();
    if choices.is_empty() {
        steps["max"] = json!(limits.max_steps);
    } else {
        steps["choices"] = json!(choices);
    }
    let mut formats = vec!["webm"];
    if media.ffmpeg_path.is_some() {
        formats.push("ogv");
    }
    json!({
        "id": model.name,
        "type": "video",
        "supports_edit": false,
        "max_frames": limits.max_frames,
        "min_frames": limits.min_frames,
        "frame_step": limits.frame_step,
        "frame_offset": limits.frame_offset,
        "image_input": limits.image_input,
        "end_image_input": limits.end_image_input,
        "max_ref_images": limits.max_ref_images,
        "continue_clip": limits.max_ref_images > 0 && media.ffmpeg_path.is_some(),
        "max_pixels": limits.max_pixels,
        "default_size": format!("{}x{}", limits.default_width, limits.default_height),
        "default_frames": limits.default_frames,
        "fps": limits.fps,
        "output_formats": formats,
        "steps": steps,
    })
}

/// What one `/v1/audio/notes` or `/v1/audio/midi` request may hold.
fn notes_limits() -> serde_json::Value {
    json!({
        "max_notes": MAX_NOTES,
        "max_tracks": MAX_TRACKS,
        "max_bends_per_note": MAX_BENDS,
        "max_bend_semitones": MAX_BEND,
        "max_audio_seconds": MAX_SECONDS,
        "max_midi_bytes": MAX_MIDI_BYTES,
    })
}
