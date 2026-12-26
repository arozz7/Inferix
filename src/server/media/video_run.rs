//! Runs one video job against `sd-server`: starts it, follows its progress, and hands the
//! clip to the job store. Holds the GPU for as long as the job lasts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use axum::body::Bytes;
use base64::Engine;
use serde_json::Value;
use tokio::time::Instant;

use super::sd_process::SdProcess;
use super::video_jobs::VideoJobs;
use super::video_wire::{report, JobState};

/// Longest wait for one call to `sd-server` that is not the clip itself.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// What the runner needs from `sd-server`, so that tests can stand in for it.
pub(crate) trait VideoApi {
    /// Start a job and return its id.
    async fn submit(&self, body: &Value) -> Result<String>;
    /// `sd-server`'s account of a job. It may hold `generation_info`.
    async fn poll(&self, id: &str) -> Result<Value>;
    /// Ask for the job to stop.
    async fn cancel(&self, id: &str) -> Result<()>;
}

impl VideoApi for SdProcess {
    async fn submit(&self, body: &Value) -> Result<String> {
        self.submit_video(body, CALL_TIMEOUT).await
    }

    async fn poll(&self, id: &str) -> Result<Value> {
        self.video_job(id, CALL_TIMEOUT).await
    }

    async fn cancel(&self, id: &str) -> Result<()> {
        self.cancel_video(id, CALL_TIMEOUT).await
    }
}

/// How a job ended.
#[derive(Debug)]
pub(crate) enum Ended {
    Clip(Bytes),
    Cancelled,
}

/// How often and for how long to follow a job.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    pub poll_every: Duration,
    pub give_up_after: Duration,
}

/// Run the job `id`, whose `sd-server` body is `body`. `cancel` is set when the client asks
/// for the job to stop. Progress goes to `jobs` as it comes.
pub(crate) async fn drive<A: VideoApi>(
    api: &A,
    jobs: &VideoJobs,
    id: &str,
    body: &Value,
    cancel: &AtomicBool,
    timing: Timing,
) -> Result<Ended> {
    // Cancelled while waiting for the GPU.
    if !jobs.start(id) {
        return Ok(Ended::Cancelled);
    }
    let upstream = api.submit(body).await?;
    let deadline = Instant::now() + timing.give_up_after;
    let mut stop_sent = false;
    loop {
        if !stop_sent && (cancel.load(Ordering::SeqCst) || Instant::now() >= deadline) {
            stop_sent = true;
            if let Err(error) = api.cancel(&upstream).await {
                tracing::warn!(error = %format!("{error:#}"), "video job did not take the cancel");
            }
        }
        let answer = api.poll(&upstream).await?;
        let job = report(&answer).map_err(|message| anyhow!(message))?;
        jobs.progress(id, job.progress);
        match job.state {
            JobState::Completed => return decode(job.clip),
            JobState::Failed => match job.failure {
                Some(cause) => bail!("sd-server reported that the job failed: {}", cause.phrase()),
                None => bail!("sd-server reported that the job failed"),
            },
            JobState::Cancelled if cancel.load(Ordering::SeqCst) => return Ok(Ended::Cancelled),
            JobState::Cancelled => bail!("the job took longer than the limit and was stopped"),
            JobState::Queued | JobState::Running => {}
        }
        tokio::time::sleep(timing.poll_every).await;
    }
}

fn decode(clip: Option<super::video_wire::Clip>) -> Result<Ended> {
    let clip = clip.ok_or_else(|| anyhow!("sd-server sent no clip"))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&clip.b64_json)
        .map_err(|_| anyhow!("sd-server sent a clip that is not base64"))?;
    Ok(Ended::Clip(Bytes::from(bytes)))
}
