//! The video jobs the server knows about: waiting, running and finished.
//!
//! A clip takes minutes, so a request only starts a job and the client comes back for the
//! result. Jobs live in memory only: a restart forgets them. A finished clip is kept for a
//! while, and only a few are kept at once, because each is tens of megabytes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use serde_json::Value;

use super::video::{VideoFormat, VideoJob};
use super::video_wire::JobState;

/// Jobs waiting or running, at most. More are turned away until one finishes.
const MAX_ACTIVE: usize = 4;
/// Finished clips kept, at most. The oldest goes first.
const MAX_CLIPS: usize = 3;

/// What a client may be told about a job.
#[derive(Debug, Clone)]
pub(crate) struct JobInfo {
    pub id: String,
    pub model: String,
    pub state: JobState,
    /// Seconds since 1970 when the job was accepted.
    pub created: u64,
    pub progress: Option<Value>,
    /// Why the job failed, in words that name no file.
    pub error: Option<String>,
    pub seed: i64,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: u32,
    /// The file format the clip will have.
    pub format: VideoFormat,
}

/// What asking to cancel a job did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CancelOutcome {
    /// There is no such job, or it has been forgotten.
    Unknown,
    /// The job was waiting and is cancelled now.
    Cancelled,
    /// The job is running; it will stop shortly.
    Requested,
    /// The job had finished already.
    Finished,
}

/// There are too many jobs waiting or running.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Full;

struct Entry {
    info: JobInfo,
    clip: Option<Bytes>,
    cancel: Arc<AtomicBool>,
    finished: Option<Instant>,
}

/// All video jobs.
pub(crate) struct VideoJobs {
    entries: Mutex<HashMap<String, Entry>>,
    keep: Duration,
}

impl VideoJobs {
    /// Jobs whose clips are kept for `keep` after they finish.
    pub(crate) fn new(keep: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            keep,
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let keep = self.keep;
        entries.retain(|_, e| e.finished.is_none_or(|at| at.elapsed() < keep));
        entries
    }

    /// Record a new job, waiting. Returns its id and the flag that asks it to stop.
    pub(crate) fn create(
        &self,
        job: &VideoJob,
        created: u64,
    ) -> Result<(String, Arc<AtomicBool>), Full> {
        let mut entries = self.lock();
        let active = entries.values().filter(|e| e.finished.is_none()).count();
        if active >= MAX_ACTIVE {
            return Err(Full);
        }
        let id = format!("vid_{}", uuid::Uuid::new_v4().simple());
        let cancel = Arc::new(AtomicBool::new(false));
        let info = JobInfo {
            id: id.clone(),
            model: job.model.name.clone(),
            state: JobState::Queued,
            created,
            progress: None,
            error: None,
            seed: job.seed,
            width: job.width,
            height: job.height,
            frames: job.frames,
            fps: job.fps,
            format: job.format,
        };
        let entry = Entry {
            info,
            clip: None,
            cancel: Arc::clone(&cancel),
            finished: None,
        };
        entries.insert(id.clone(), entry);
        Ok((id, cancel))
    }

    /// The job has the GPU and has started. `false` if it was cancelled while it waited.
    pub(crate) fn start(&self, id: &str) -> bool {
        let mut entries = self.lock();
        match entries.get_mut(id) {
            Some(entry) if entry.info.state == JobState::Queued => {
                entry.info.state = JobState::Running;
                true
            }
            _ => false,
        }
    }

    /// Record how far a running job has got. An answer with no progress keeps the last.
    pub(crate) fn progress(&self, id: &str, progress: Option<Value>) {
        if let (Some(entry), Some(progress)) = (self.lock().get_mut(id), progress) {
            entry.info.progress = Some(progress);
        }
    }

    /// The job is over: a clip, a failure with its reason, or a cancellation.
    pub(crate) fn finish(
        &self,
        id: &str,
        state: JobState,
        clip: Option<Bytes>,
        error: Option<String>,
    ) {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(id) else {
            return;
        };
        entry.info.state = state;
        entry.info.error = error;
        entry.clip = clip;
        entry.finished = Some(Instant::now());
        drop_oldest_clips(&mut entries);
    }

    /// What is known about the job.
    pub(crate) fn get(&self, id: &str) -> Option<JobInfo> {
        self.lock().get(id).map(|e| e.info.clone())
    }

    /// The clip of a completed job.
    pub(crate) fn clip(&self, id: &str) -> Option<Bytes> {
        self.lock().get(id).and_then(|e| e.clip.clone())
    }

    /// Ask for a job to stop.
    pub(crate) fn cancel(&self, id: &str) -> CancelOutcome {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(id) else {
            return CancelOutcome::Unknown;
        };
        if entry.finished.is_some() {
            return CancelOutcome::Finished;
        }
        entry.cancel.store(true, Ordering::SeqCst);
        if entry.info.state == JobState::Queued {
            entry.info.state = JobState::Cancelled;
            entry.finished = Some(Instant::now());
            return CancelOutcome::Cancelled;
        }
        CancelOutcome::Requested
    }
}

/// Keep the newest `MAX_CLIPS` clips; older finished jobs keep their record only.
fn drop_oldest_clips(entries: &mut HashMap<String, Entry>) {
    let mut with_clip: Vec<(Instant, String)> = entries
        .iter()
        .filter(|(_, e)| e.clip.is_some())
        .filter_map(|(id, e)| Some((e.finished?, id.clone())))
        .collect();
    if with_clip.len() <= MAX_CLIPS {
        return;
    }
    with_clip.sort();
    for (_, id) in &with_clip[..with_clip.len() - MAX_CLIPS] {
        if let Some(entry) = entries.get_mut(id) {
            entry.clip = None;
        }
    }
}
