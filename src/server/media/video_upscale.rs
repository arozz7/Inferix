//! Checks a request to make a video clip sharper and larger, which SeedVR2 does.
//!
//! The clip is turned into an H.264 file first (see `video_upscale_process`), and what is
//! known about that file, its length and size, is checked here together with the settings.

use axum::body::Bytes;

use super::video::VideoFormat;
use crate::config::VideoUpscaleConfig;

/// The license of the SeedVR2 code and weights.
pub(crate) const LICENSE: &str = "Apache-2.0";
/// The longest clip, in seconds. A clip of this length takes about ten minutes.
pub(crate) const MAX_SECONDS: f64 = 15.0;
/// The shortest clip, in seconds.
const MIN_SECONDS: f64 = 0.5;
/// The longest and the shortest side of a clip that is sent. Upscaling a larger one gains
/// little and takes a graphics card with room for more than the language model leaves.
const MAX_LONG_SIDE: u32 = 1280;
const MAX_SHORT_SIDE: u32 = 720;
const MIN_SIDE: u32 = 64;
/// The most that the short side of the result may be, and the most for its long side.
pub(crate) const MAX_RESOLUTION: u32 = 1080;
pub(crate) const MAX_RESULT_LONG_SIDE: u32 = 1920;
/// The seed of a job whose request names none: the same clip then gives the same result.
const DEFAULT_SEED: i64 = 42;

/// The SeedVR2 models, in the order they are offered. The first one that is set up is used
/// when a request names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Model {
    /// Crisper, faster and smaller.
    Seed3b,
    /// Softer and more natural, and slower.
    Seed7b,
}

impl Model {
    const ALL: [Self; 2] = [Self::Seed3b, Self::Seed7b];

    /// The name clients send as `model`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Seed3b => "seedvr2-3b",
            Self::Seed7b => "seedvr2-7b",
        }
    }

    /// The weights file, as named in the settings.
    pub(crate) fn file(self, config: &VideoUpscaleConfig) -> &str {
        match self {
            Self::Seed3b => &config.model_3b,
            Self::Seed7b => &config.model_7b,
        }
    }

    /// How many of the model's blocks wait in system memory, so that it fits the card.
    pub(crate) fn blocks_to_swap(self) -> u32 {
        match self {
            Self::Seed3b => 16,
            Self::Seed7b => 32,
        }
    }

    /// The models whose weights are in place.
    pub(crate) fn available(config: &VideoUpscaleConfig) -> Vec<Self> {
        if !config.is_configured() {
            return Vec::new();
        }
        Self::ALL
            .into_iter()
            .filter(|model| config.has(model.file(config)))
            .collect()
    }
}

/// The kinds of clip that are accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Container {
    Mp4,
    Webm,
    Ogv,
}

impl Container {
    /// The kind of file that `bytes` start like. File names and content types are not believed.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [0x1A, 0x45, 0xDF, 0xA3, ..] => Some(Self::Webm),
            [b'O', b'g', b'g', b'S', ..] => Some(Self::Ogv),
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some(Self::Mp4),
            _ => None,
        }
    }

    /// The name `ffmpeg` is told to read the file as. It does not guess: some of what it can
    /// guess is a playlist, which makes it open other files.
    pub(crate) fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Mp4 => "mov",
            Self::Webm => "matroska",
            Self::Ogv => "ogg",
        }
    }
}

/// What is known about a clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Info {
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
}

impl Info {
    fn short_side(self) -> u32 {
        self.width.min(self.height)
    }

    fn long_side(self) -> u32 {
        self.width.max(self.height)
    }
}

/// What `ffmpeg -i` says about a clip, which it writes as text: the length on one line and
/// the size of the picture on the line of the video stream.
pub(crate) fn parse_probe(text: &str) -> Option<Info> {
    let seconds = text.lines().find_map(|line| {
        let time = line.trim().strip_prefix("Duration:")?.split(',').next()?;
        let mut parts = time.trim().split(':');
        let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
        Some(
            hours.parse::<f64>().ok()? * 3600.0
                + minutes.parse::<f64>().ok()? * 60.0
                + seconds.parse::<f64>().ok()?,
        )
    })?;
    let (width, height) = text.lines().find_map(|line| {
        let (_, stream) = line.split_once("Video:")?;
        stream.split(',').find_map(|piece| {
            let size = piece.split_whitespace().next()?;
            let (width, height) = size.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
    })?;
    Some(Info {
        seconds,
        width,
        height,
    })
}

/// What a request asks for, apart from the clip.
#[derive(Debug, Default)]
pub(crate) struct Settings {
    resolution: Option<u32>,
    model: Option<String>,
    format: Option<VideoFormat>,
    seed: Option<i64>,
}

/// A request's clip and its settings, out of the form's parts.
pub(crate) fn read_form(parts: Vec<(String, Bytes)>) -> Result<(Bytes, Settings), String> {
    let (mut clip, mut settings) = (None, Settings::default());
    for (name, content) in parts {
        let repeated = match name.as_str() {
            "video" => clip.replace(content).is_some(),
            "resolution" => settings
                .resolution
                .replace(number(&name, &content)?)
                .is_some(),
            "seed" => settings.seed.replace(number(&name, &content)?).is_some(),
            "model" => settings.model.replace(text(&name, &content)?).is_some(),
            "format" => {
                let format = match text(&name, &content)?.as_str() {
                    "webm" => VideoFormat::Webm,
                    "ogv" => VideoFormat::Ogv,
                    _ => return Err("`format` must be webm or ogv".into()),
                };
                settings.format.replace(format).is_some()
            }
            _ => {
                return Err(format!(
                    "unknown field `{name}`; send `video`, and optionally `resolution`, \
                     `model`, `format` and `seed`"
                ))
            }
        };
        if repeated {
            return Err(format!("`{name}` was sent twice"));
        }
    }
    let clip = clip.ok_or("send the clip as a file, in `video`")?;
    Ok((clip, settings))
}

fn text(name: &str, content: &[u8]) -> Result<String, String> {
    std::str::from_utf8(content)
        .map(|text| text.trim().to_string())
        .map_err(|_| format!("`{name}` must be text"))
}

fn number<T: std::str::FromStr>(name: &str, content: &[u8]) -> Result<T, String> {
    text(name, content)?
        .parse()
        .map_err(|_| format!("`{name}` must be a whole number"))
}

/// A request that has been checked.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VideoUpscaleJob {
    pub model: Model,
    /// The short side of the result, in pixels.
    pub resolution: u32,
    pub format: VideoFormat,
    pub seed: i64,
    pub source: Info,
}

/// Check the settings against the clip they are for and the models that are set up.
pub(crate) fn plan(
    settings: Settings,
    info: Info,
    config: &VideoUpscaleConfig,
) -> Result<VideoUpscaleJob, String> {
    let available = Model::available(config);
    let first = available.first().copied().ok_or(
        "video upscaling has no model in place; see `[media.video_upscale]` in the README",
    )?;
    let model = match settings.model.as_deref() {
        None => first,
        Some(name) => available
            .iter()
            .copied()
            .find(|model| model.name() == name)
            .ok_or_else(|| {
                let names: Vec<_> = available.iter().map(|model| model.name()).collect();
                format!("unknown model; available: {}", names.join(", "))
            })?,
    };

    if !(MIN_SECONDS..=MAX_SECONDS).contains(&info.seconds) {
        return Err(format!(
            "a clip must be from {MIN_SECONDS} to {MAX_SECONDS} seconds long"
        ));
    }
    if info.short_side() < MIN_SIDE
        || info.long_side() > MAX_LONG_SIDE
        || info.short_side() > MAX_SHORT_SIDE
    {
        return Err(format!(
            "a clip may be at most {MAX_LONG_SIDE}x{MAX_SHORT_SIDE} (or {MAX_SHORT_SIDE}x{MAX_LONG_SIDE}) \
             and at least {MIN_SIDE} pixels on each side; this one is {}x{}",
            info.width, info.height
        ));
    }

    // The most the short side can grow to, with the result's long side kept in bounds.
    let short = u64::from(info.short_side());
    let most = (u64::from(MAX_RESULT_LONG_SIDE) * short / u64::from(info.long_side()))
        .min(u64::from(MAX_RESOLUTION)) as u32;
    let resolution = match settings.resolution {
        Some(asked) => asked,
        None => (info.short_side() * 2).min(most),
    };
    if resolution <= info.short_side() || resolution > most {
        return Err(format!(
            "`resolution`, the short side of the result, must be from {} to {most} for a clip \
             that is {}x{}",
            info.short_side() + 1,
            info.width,
            info.height
        ));
    }
    let seed = settings.seed.unwrap_or(DEFAULT_SEED);
    if seed < 0 {
        return Err("`seed` must not be negative".into());
    }
    Ok(VideoUpscaleJob {
        model,
        resolution,
        format: settings.format.unwrap_or(VideoFormat::Webm),
        seed,
        source: info,
    })
}
