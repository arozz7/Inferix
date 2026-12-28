//! `[media]`: image and video models served by `sd-server`, which borrows the GPU from llama-server,
//! and `[media.speech]`, which runs on the CPU.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::background::BackgroundConfig;
use super::lora::LoraConfig;
use super::mesh::MeshConfig;
use super::music::MusicConfig;
use super::reflection::ReflectionConfig;
use super::segment::SegmentConfig;
use super::similarity::SimilarityConfig;
use super::sizes::SizeLimits;
use super::upscale::UpscaleConfig;
use super::video_upscale::VideoUpscaleConfig;
use super::voice_design::VoiceDesignConfig;

/// Settings for the media endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaConfig {
    /// The `sd-server` program of stable-diffusion.cpp. Unset turns image generation off.
    pub sd_server_path: Option<PathBuf>,
    /// Port `sd-server` listens on, on this machine only.
    pub internal_port: u16,
    /// Seconds without an image job before a chat request may take the GPU back.
    pub quiet_period_secs: u64,
    /// Longest wait for `sd-server` to start.
    pub startup_timeout_secs: u64,
    /// Longest wait for one image job. The first job on a model includes reading it.
    pub request_timeout_secs: u64,
    /// The `ffmpeg` program, built with `libtheora`. Unset turns `ogv` video output off.
    pub ffmpeg_path: Option<PathBuf>,
    /// Quality of Ogg Theora video, 0 to 10. 7 is close to the source at a tenth of the size.
    pub theora_quality: u32,
    /// The image models (`[[media.models]]`). The first is used when a request names none.
    pub models: Vec<MediaModel>,
    /// Text to speech (`[media.speech]`).
    pub speech: SpeechConfig,
    /// Sound effects (`[media.sfx]`).
    pub sfx: SfxConfig,
    /// Selecting things in a picture by name, box or click (`[media.segment]`).
    pub segment: SegmentConfig,
    /// Background removal (`[media.background]`).
    pub background: BackgroundConfig,
    /// How alike pictures look (`[media.similarity]`).
    pub similarity: SimilarityConfig,
    /// Upscaling (`[media.upscale]`).
    pub upscale: UpscaleConfig,
    /// Reflection removal (`[media.reflection]`).
    pub reflection: ReflectionConfig,
    /// Sharper, larger video (`[media.video_upscale]`).
    pub video_upscale: VideoUpscaleConfig,
    /// Voices from a description (`[media.voice_design]`).
    pub voice_design: VoiceDesignConfig,
    /// Style LoRAs (`[media.lora]`).
    pub lora: LoraConfig,
    /// 3D models from a picture (`[media.mesh]`).
    pub mesh: MeshConfig,
    /// Music (`[media.music]`).
    pub music: MusicConfig,
}

/// Text to speech: Kokoro, run by `sherpa-onnx-offline-tts` once for each request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechConfig {
    /// The `sherpa-onnx-offline-tts` program, version 1.x. Unset turns speech off.
    pub program: Option<PathBuf>,
    /// Folder of the Kokoro multi-language v1.0 model, as `sherpa-onnx` publishes it.
    pub model_dir: Option<PathBuf>,
    /// Processor threads for one request.
    pub threads: u32,
    /// The voice used when a request names none.
    pub default_voice: String,
    /// Longest wait for one request.
    pub timeout_secs: u64,
    /// Folder of reference clips for cloned voices: `name.wav`, and `name.txt` with the
    /// words spoken in it (ZipVoice needs them). A request names a voice by `name`.
    pub voices_dir: Option<PathBuf>,
    /// Folder of the ZipVoice model (`sherpa-onnx-zipvoice-distill-int8-zh-en-emilia`).
    pub zipvoice_dir: Option<PathBuf>,
    /// The ZipVoice vocoder, `vocos_24khz.onnx`.
    pub zipvoice_vocoder: Option<PathBuf>,
    /// Folder of the Pocket TTS model (`sherpa-onnx-pocket-tts-int8-2026-01-26`).
    pub pocket_dir: Option<PathBuf>,
    /// The clone model used when a request names a clip but no model.
    pub clone_model: String,
}

impl Default for SpeechConfig {
    fn default() -> Self {
        Self {
            program: None,
            model_dir: None,
            threads: 8,
            default_voice: "af_heart".into(),
            timeout_secs: 300,
            voices_dir: None,
            zipvoice_dir: None,
            zipvoice_vocoder: None,
            pocket_dir: None,
            clone_model: "zipvoice".into(),
        }
    }
}

impl SpeechConfig {
    /// Can Kokoro's own voices be spoken?
    pub fn kokoro_ready(&self) -> bool {
        self.program.is_some() && self.model_dir.is_some()
    }

    /// Can ZipVoice speak in the voices folder's clips?
    pub fn zipvoice_ready(&self) -> bool {
        self.program.is_some()
            && self.voices_dir.is_some()
            && self.zipvoice_dir.is_some()
            && self.zipvoice_vocoder.is_some()
    }

    /// Can Pocket TTS speak in the voices folder's clips?
    pub fn pocket_ready(&self) -> bool {
        self.program.is_some() && self.voices_dir.is_some() && self.pocket_dir.is_some()
    }

    /// Is any speech model set up?
    pub fn is_configured(&self) -> bool {
        self.kokoro_ready() || self.zipvoice_ready() || self.pocket_ready()
    }
}

/// What a media model makes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    /// Pictures, from `sd-server`.
    #[default]
    Image,
    /// Sound effects, from the Python worker.
    Sound,
    /// Short clips, from `sd-server`.
    Video,
    /// Music, from a program run for each track. Nothing stays loaded.
    Music,
    /// Selecting things in a picture, from the Python worker with SAM 3.
    Segment,
}

/// The name clients send to ask for Stable Audio Open.
pub const SFX_MODEL: &str = "stable-audio-open";
/// The name clients send to ask for MOSS-SoundEffect v2.0.
pub const MOSS_MODEL: &str = "moss-soundeffect-v2";

/// Sound effects. Stable Audio Open is set up here; MOSS-SoundEffect v2.0 under `moss`.
/// Each is run by a Python worker that borrows the GPU, from its own Python environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SfxConfig {
    /// The Python that has `torch` and `diffusers`. Unset turns Stable Audio Open off.
    pub python: Option<PathBuf>,
    /// Folder of the Stable Audio Open 1.0 model, in the `diffusers` layout.
    pub model_dir: Option<PathBuf>,
    /// The worker script.
    pub worker: PathBuf,
    /// Port the worker listens on, on this machine only.
    pub internal_port: u16,
    /// Longest wait for the worker to load Stable Audio Open and start.
    pub startup_timeout_secs: u64,
    /// Longest wait for one clip.
    pub request_timeout_secs: u64,
    /// Denoising steps when a request sets none.
    pub default_steps: u32,
    /// Longest clip, in seconds. Stable Audio Open cannot make more than 47.
    pub max_seconds: f64,
    /// MOSS-SoundEffect v2.0.
    pub moss: MossConfig,
}

/// MOSS-SoundEffect v2.0, in a Python environment of its own (it needs older libraries).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MossConfig {
    /// The Python of that environment. Unset turns MOSS off.
    pub python: Option<PathBuf>,
    /// Folder of the `OpenMOSS-Team/MOSS-SoundEffect-v2.0` model.
    pub model_dir: Option<PathBuf>,
    /// A clone of the `OpenMOSS/MOSS-TTS` repository, which holds the pipeline code.
    pub code_dir: Option<PathBuf>,
    /// Longest wait for the worker to load the model; the first load reads 11 GB.
    pub startup_timeout_secs: u64,
    /// Denoising steps when a request sets none.
    pub default_steps: u32,
    /// Longest clip, in seconds. The model cannot make more than 30.
    pub max_seconds: f64,
    /// Seconds added to a clip's length to size the latent the model works on. Latents
    /// barely longer than the clip sometimes give silence.
    pub latent_margin_seconds: f64,
}

impl Default for SfxConfig {
    fn default() -> Self {
        Self {
            python: None,
            model_dir: None,
            worker: PathBuf::from("scripts/sfx/sfx_worker.py"),
            internal_port: 7435,
            startup_timeout_secs: 600,
            request_timeout_secs: 300,
            default_steps: 100,
            max_seconds: 47.0,
            moss: MossConfig::default(),
        }
    }
}

impl Default for MossConfig {
    fn default() -> Self {
        Self {
            python: None,
            model_dir: None,
            code_dir: None,
            startup_timeout_secs: 600,
            default_steps: 50,
            max_seconds: 30.0,
            latent_margin_seconds: 4.0,
        }
    }
}

impl MossConfig {
    /// Are the Python, the model and its code all set?
    pub fn is_ready(&self) -> bool {
        self.python.is_some() && self.model_dir.is_some() && self.code_dir.is_some()
    }
}

impl SfxConfig {
    /// Is there a Python to run and a model for it?
    pub fn stable_ready(&self) -> bool {
        self.python.is_some() && self.model_dir.is_some()
    }

    /// Is any sound model set up?
    pub fn is_configured(&self) -> bool {
        self.stable_ready() || self.moss.is_ready()
    }

    /// The names of the sound models that are set up, Stable Audio Open first.
    pub fn models(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.stable_ready() {
            names.push(SFX_MODEL);
        }
        if self.moss.is_ready() {
            names.push(MOSS_MODEL);
        }
        names
    }

    /// The model called `name`, as the GPU slot knows it.
    pub fn model(&self, name: &str) -> MediaModel {
        MediaModel {
            name: name.to_string(),
            kind: MediaKind::Sound,
            ..MediaModel::default()
        }
    }

    /// Steps used when a request for `model` sets none, and the longest clip it may ask for.
    pub fn limits(&self, model: &str) -> (u32, f64) {
        match model {
            MOSS_MODEL => (self.moss.default_steps, self.moss.max_seconds),
            _ => (self.default_steps, self.max_seconds),
        }
    }
}

/// What one video model can make. The defaults are those of LTX-2.5 on a 16 GB card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoLimits {
    /// Most frames in a clip.
    pub max_frames: u32,
    /// Fewest frames in a clip.
    pub min_frames: u32,
    /// A clip has `frame_step` * k + `frame_offset` frames: 8k+1 for LTX-2.5, 17k+5 for
    /// MiniMax H3.
    pub frame_step: u32,
    /// See `frame_step`.
    pub frame_offset: u32,
    /// Take a starting picture (`image`) in a request.
    pub image_input: bool,
    /// Take an end picture (`end_image`) in a request, as well as a starting one.
    pub end_image_input: bool,
    /// Most reference pictures (`ref_images`) a request may send. 0 takes none.
    pub max_ref_images: u32,
    /// Most pixels in a frame, width times height.
    pub max_pixels: u32,
    /// Width when a request sets no size.
    pub default_width: u32,
    /// Height when a request sets no size.
    pub default_height: u32,
    /// Frames when a request sets none.
    pub default_frames: u32,
    /// Frames a second in the clip.
    pub fps: u32,
    /// Denoising steps when a request sets none.
    pub steps: u32,
    /// Most steps a request may ask for. Not used by a model with `sigmas`.
    pub max_steps: u32,
    /// For a model that only works on the noise schedules it was trained for: the schedule
    /// for each number of steps, such as `"4" = [1.0, 0.68, 0.2, 0.04, 0.0]`. A request may
    /// then ask for these numbers of steps and no others.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sigmas: BTreeMap<String, Vec<f64>>,
}

impl Default for VideoLimits {
    fn default() -> Self {
        Self {
            max_frames: 97,
            min_frames: 9,
            frame_step: 8,
            frame_offset: 1,
            image_input: true,
            end_image_input: true,
            max_ref_images: 0,
            max_pixels: 960 * 544,
            default_width: 960,
            default_height: 544,
            default_frames: 97,
            fps: 24,
            steps: 8,
            max_steps: 50,
            sigmas: BTreeMap::new(),
        }
    }
}

impl VideoLimits {
    /// The numbers of steps the model has a schedule for, smallest first. Empty for a model
    /// that takes any number.
    pub fn step_choices(&self) -> Vec<u32> {
        let mut choices: Vec<u32> = self
            .sigmas
            .keys()
            .filter_map(|key| key.parse().ok())
            .collect();
        choices.sort_unstable();
        choices
    }

    /// The schedule for a clip of this many steps, if the model has schedules.
    pub fn schedule(&self, steps: u32) -> Option<&[f64]> {
        self.sigmas.get(&steps.to_string()).map(Vec::as_slice)
    }

    fn check_schedules(&self) -> Result<(), String> {
        for (key, schedule) in &self.sigmas {
            let steps: usize = key
                .parse()
                .map_err(|_| format!("sigmas key `{key}` is not a number of steps"))?;
            if schedule.len() != steps + 1 {
                return Err(format!(
                    "the sigmas for {steps} steps have {} values; a schedule needs {} values",
                    schedule.len(),
                    steps + 1
                ));
            }
        }
        if !self.sigmas.is_empty() && self.schedule(self.steps).is_none() {
            return Err(format!("steps = {} has no schedule in sigmas", self.steps));
        }
        Ok(())
    }

    /// Can a clip have this many frames, leaving `max_frames` aside?
    pub fn allows_frames(&self, frames: u32) -> bool {
        frames >= self.min_frames
            && frames
                .checked_sub(self.frame_offset)
                .and_then(|rest| rest.checked_rem(self.frame_step))
                == Some(0)
    }

    /// The frame counts in words, for error messages: `8k+1 (9, 17, 25, ...)`.
    pub fn frame_rule(&self) -> String {
        let (step, offset) = (
            u64::from(self.frame_step.max(1)),
            u64::from(self.frame_offset),
        );
        let past = u64::from(self.min_frames).saturating_sub(offset);
        let first = offset + past.div_ceil(step) * step;
        format!(
            "{step}k+{offset} ({first}, {}, {}, ...)",
            first + step,
            first + 2 * step
        )
    }
}

/// One image or video model.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaModel {
    /// The name clients send as `model`.
    pub name: String,
    /// `sd-server` arguments that load the model and set its defaults.
    #[serde(default)]
    pub args: Vec<String>,
    /// Pass `guidance_scale` and `negative_prompt` on. Leave off for distilled models,
    /// which run at a guidance of 1 and are spoiled by any other.
    #[serde(default)]
    pub accepts_guidance: bool,
    /// What the model makes. Leave unset for the models in `[[media.models]]`.
    #[serde(default)]
    pub kind: MediaKind,
    /// What a `video` model can make (`[media.models.video]`). Ignored for the others.
    #[serde(default)]
    pub video: VideoLimits,
    /// The picture sizes an `image` model accepts (`[media.models.sizes]`), listed on
    /// `/v1/media/models` and checked on every request. Ignored for the others.
    #[serde(default)]
    pub sizes: SizeLimits,
}

impl Default for MediaConfig {
    fn default() -> Self {
        Self {
            sd_server_path: None,
            internal_port: 7434,
            quiet_period_secs: 60,
            startup_timeout_secs: 600,
            request_timeout_secs: 900,
            ffmpeg_path: None,
            theora_quality: 7,
            models: Vec::new(),
            speech: SpeechConfig::default(),
            sfx: SfxConfig::default(),
            segment: SegmentConfig::default(),
            background: BackgroundConfig::default(),
            similarity: SimilarityConfig::default(),
            upscale: UpscaleConfig::default(),
            reflection: ReflectionConfig::default(),
            video_upscale: VideoUpscaleConfig::default(),
            voice_design: VoiceDesignConfig::default(),
            lora: LoraConfig::default(),
            mesh: MeshConfig::default(),
            music: MusicConfig::default(),
        }
    }
}

impl MediaConfig {
    /// Settings that parse but could never work, said at startup and not on the first job.
    pub fn check(&self) -> Result<(), String> {
        for model in self.image_models() {
            model
                .sizes
                .check()
                .map_err(|problem| format!("image model `{}`: sizes: {problem}", model.name))?;
        }
        for model in self.video_models() {
            let (name, limits) = (&model.name, &model.video);
            if limits.frame_step == 0 {
                return Err(format!("video model `{name}`: frame_step must not be 0"));
            }
            if !limits.allows_frames(limits.default_frames) {
                return Err(format!(
                    "video model `{name}`: default_frames = {} is not {}",
                    limits.default_frames,
                    limits.frame_rule()
                ));
            }
            if limits.default_frames > limits.max_frames {
                return Err(format!(
                    "video model `{name}`: default_frames = {} is more than max_frames = {}",
                    limits.default_frames, limits.max_frames
                ));
            }
            limits
                .check_schedules()
                .map_err(|problem| format!("video model `{name}`: {problem}"))?;
            let makes_sound = model.args.iter().any(|arg| arg == "--audio-vae");
            if makes_sound && self.ffmpeg_path.is_none() {
                return Err(format!(
                    "video model `{name}` has --audio-vae: sd-server needs ffmpeg to save sound, \
                     so set ffmpeg_path"
                ));
            }
        }
        Ok(())
    }

    /// The image models, in the order they are set up.
    pub fn image_models(&self) -> impl Iterator<Item = &MediaModel> {
        self.models.iter().filter(|m| m.kind == MediaKind::Image)
    }

    /// The video models, in the order they are set up.
    pub fn video_models(&self) -> impl Iterator<Item = &MediaModel> {
        self.models.iter().filter(|m| m.kind == MediaKind::Video)
    }

    /// Is there a program to run and an image model for it?
    pub fn is_configured(&self) -> bool {
        self.sd_server_path.is_some() && self.image_models().next().is_some()
    }

    /// The image model called `name`, or the first one when no name is given.
    pub fn find(&self, name: Option<&str>) -> Option<&MediaModel> {
        match name {
            Some(name) => self.image_models().find(|model| model.name == name),
            None => self.image_models().next(),
        }
    }

    /// The video model called `name`, or the first one when no name is given.
    pub fn find_video(&self, name: Option<&str>) -> Option<&MediaModel> {
        match name {
            Some(name) => self.video_models().find(|model| model.name == name),
            None => self.video_models().next(),
        }
    }
}
