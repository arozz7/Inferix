//! Media endpoints. Images: `sd-server` takes the GPU from llama-server for as long as it
//! is needed. Speech: a program run for each request, on the CPU.

pub(crate) mod catalog;
#[cfg(test)]
mod catalog_tests;
mod child_run;
mod child_server;
#[cfg(test)]
mod child_server_tests;
pub(crate) mod cutout;
mod cutout_holes;
#[cfg(test)]
mod cutout_holes_tests;
pub(crate) mod cutout_process;
#[cfg(test)]
mod cutout_tests;
pub(crate) mod edits;
#[cfg(test)]
mod edits_tests;
pub(crate) mod failure;
#[cfg(test)]
mod failure_tests;
pub(crate) mod glb;
#[cfg(test)]
mod glb_tests;
pub(crate) mod images;
#[cfg(test)]
mod images_tests;
pub(crate) mod jobs;
pub(crate) mod kandinsky_process;
mod kokoro_voices;
mod loras;
#[cfg(test)]
mod loras_tests;
pub(crate) mod masks;
#[cfg(test)]
mod masks_tests;
pub(crate) mod media_process;
pub(crate) mod mesh;
pub(crate) mod mesh_check;
pub(crate) mod mesh_check_process;
#[cfg(test)]
mod mesh_check_tests;
pub(crate) mod mesh_process;
#[cfg(test)]
mod mesh_tests;
pub(crate) mod music;
pub(crate) mod music_clip;
#[cfg(test)]
mod music_clip_tests;
#[cfg(test)]
mod music_guidance_tests;
pub(crate) mod music_loop;
#[cfg(test)]
mod music_loop_tests;
pub(crate) mod music_meta;
#[cfg(test)]
mod music_meta_tests;
pub(crate) mod music_perform;
#[cfg(test)]
mod music_perform_tests;
pub(crate) mod music_planner;
#[cfg(test)]
mod music_planner_tests;
pub(crate) mod music_process;
pub(crate) mod music_styles;
#[cfg(test)]
mod music_tests;
pub(crate) mod music_upload;
pub(crate) mod music_wav;
#[cfg(test)]
mod music_wav_tests;
pub(crate) mod notes_patch;
#[cfg(test)]
mod notes_patch_tests;
pub(crate) mod notes_presets;
#[cfg(test)]
mod notes_presets_tests;
pub(crate) mod notes_process;
pub(crate) mod notes_rate;
pub(crate) mod notes_voices;
pub(crate) mod picture_program;
mod png_clean;
#[cfg(test)]
mod png_clean_tests;
pub(crate) mod reflection;
pub(crate) mod reflection_process;
#[cfg(test)]
mod reflection_tests;
pub(crate) mod sd_process;
#[cfg(test)]
mod sd_process_tests;
pub(crate) mod segment;
pub(crate) mod segment_process;
#[cfg(test)]
mod segment_tests;
pub(crate) mod sfx;
pub(crate) mod sfx_process;
#[cfg(test)]
mod sfx_tests;
pub(crate) mod similarity;
pub(crate) mod similarity_process;
#[cfg(test)]
mod similarity_tests;
pub(crate) mod slot;
#[cfg(test)]
mod slot_tests;
pub(crate) mod speech;
mod speech_args;
#[cfg(test)]
mod speech_args_tests;
mod speech_command;
mod speech_numbers;
#[cfg(test)]
mod speech_numbers_tests;
pub(crate) mod speech_process;
#[cfg(test)]
mod speech_tests;
mod speech_text;
#[cfg(test)]
mod speech_text_tests;
mod speech_voices;
pub(crate) mod stems_process;
pub(crate) mod temp_sweep;
pub(crate) mod tileable;
#[cfg(test)]
mod tileable_tests;
pub(crate) mod upscale;
pub(crate) mod upscale_process;
#[cfg(test)]
mod upscale_tests;
pub(crate) mod video;
pub(crate) mod video_continue;
#[cfg(test)]
mod video_continue_tests;
pub(crate) mod video_convert;
#[cfg(test)]
mod video_convert_tests;
pub(crate) mod video_jobs;
#[cfg(test)]
mod video_jobs_tests;
pub(crate) mod video_run;
#[cfg(test)]
mod video_run_tests;
#[cfg(test)]
mod video_tests;
pub(crate) mod video_upscale;
pub(crate) mod video_upscale_process;
#[cfg(test)]
mod video_upscale_tests;
pub(crate) mod video_wire;
#[cfg(test)]
mod video_wire_tests;
pub(crate) mod voice_design;
#[cfg(test)]
mod voice_design_tests;
pub(crate) mod voice_process;
pub(crate) mod winky_process;
