//! Video jobs: what each one remembers of its request. The store itself is [`super::jobs`].

use super::jobs::Jobs;
use super::video::{VideoFormat, VideoJob};

/// What a video job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct VideoDetails {
    pub model: String,
    pub seed: i64,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: u32,
    pub format: VideoFormat,
}

impl From<&VideoJob> for VideoDetails {
    fn from(job: &VideoJob) -> Self {
        Self {
            model: job.model.name.clone(),
            seed: job.seed,
            width: job.width,
            height: job.height,
            frames: job.frames,
            fps: job.fps,
            format: job.format,
        }
    }
}

pub(crate) type VideoJobs = Jobs<VideoDetails>;
