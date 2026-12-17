//! Jobs that take minutes, such as a video clip or a 3D model: waiting, running and finished.
//!
//! A request only starts a job and the client comes back for the result. Jobs live in memory
//! only: a restart forgets them. A finished result is kept for a while, and only a few are
//! kept at once, because each can be tens of megabytes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use serde_json::Value;

use super::video_wire::JobState;

/// Jobs waiting or running, at most. More are turned away until one finishes.
const MAX_ACTIVE: usize = 4;
/// Finished results kept, at most. The oldest goes first.
const MAX_RESULTS: usize = 3;

/// What a client may be told about a job. `D` is what the job remembers of its request.
#[derive(Debug, Clone)]
pub(crate) struct JobInfo<D> {
    pub id: String,
    pub state: JobState,
    /// Seconds since 1970 when the job was accepted.
    pub created: u64,
    pub progress: Option<Value>,
    /// Why the job failed, in words that name no file.
    pub error: Option<String>,
    pub details: D,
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

struct Entry<D, R> {
    info: JobInfo<D>,
    result: Option<R>,
    cancel: Arc<AtomicBool>,
    finished: Option<Instant>,
}

/// All jobs of one kind.
pub(crate) struct Jobs<D, R = Bytes> {
    entries: Mutex<HashMap<String, Entry<D, R>>>,
    keep: Duration,
    /// How many finished results are held at once.
    max_results: usize,
    /// What every id starts with.
    prefix: &'static str,
}

impl<D: Clone, R: Clone> Jobs<D, R> {
    /// Jobs with ids starting `prefix`, whose results are kept for `keep` after they finish.
    pub(crate) fn new(prefix: &'static str, keep: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            keep,
            max_results: MAX_RESULTS,
            prefix,
        }
    }

    /// Hold at most `count` finished results, for jobs whose results are large.
    pub(crate) fn holding(mut self, count: usize) -> Self {
        self.max_results = count;
        self
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Entry<D, R>>> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let keep = self.keep;
        entries.retain(|_, e| e.finished.is_none_or(|at| at.elapsed() < keep));
        entries
    }

    /// Record a new job, waiting. Returns its id and the flag that asks it to stop.
    pub(crate) fn create(
        &self,
        details: D,
        created: u64,
    ) -> Result<(String, Arc<AtomicBool>), Full> {
        let mut entries = self.lock();
        let active = entries.values().filter(|e| e.finished.is_none()).count();
        if active >= MAX_ACTIVE {
            return Err(Full);
        }
        let id = format!("{}_{}", self.prefix, uuid::Uuid::new_v4().simple());
        let cancel = Arc::new(AtomicBool::new(false));
        let info = JobInfo {
            id: id.clone(),
            state: JobState::Queued,
            created,
            progress: None,
            error: None,
            details,
        };
        let entry = Entry {
            info,
            result: None,
            cancel: Arc::clone(&cancel),
            finished: None,
        };
        entries.insert(id.clone(), entry);
        Ok((id, cancel))
    }

    /// The job has started. `false` if it was cancelled while it waited.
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

    /// Change what a job remembers, such as what was learned while it ran.
    pub(crate) fn update(&self, id: &str, change: impl FnOnce(&mut D)) {
        if let Some(entry) = self.lock().get_mut(id) {
            change(&mut entry.info.details);
        }
    }

    /// The job is over: a result, a failure with its reason, or a cancellation.
    pub(crate) fn finish(
        &self,
        id: &str,
        state: JobState,
        result: Option<R>,
        error: Option<String>,
    ) {
        let mut entries = self.lock();
        let Some(entry) = entries.get_mut(id) else {
            return;
        };
        entry.info.state = state;
        entry.info.error = error;
        entry.result = result;
        entry.finished = Some(Instant::now());
        drop_oldest_results(&mut entries, self.max_results);
    }

    /// What is known about the job.
    pub(crate) fn get(&self, id: &str) -> Option<JobInfo<D>> {
        self.lock().get(id).map(|e| e.info.clone())
    }

    /// The file a completed job made.
    pub(crate) fn result(&self, id: &str) -> Option<R> {
        self.lock().get(id).and_then(|e| e.result.clone())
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

/// Keep the newest `MAX_RESULTS` results; older finished jobs keep their record only.
fn drop_oldest_results<D, R>(entries: &mut HashMap<String, Entry<D, R>>, keep: usize) {
    let mut with_result: Vec<(Instant, String)> = entries
        .iter()
        .filter(|(_, e)| e.result.is_some())
        .filter_map(|(id, e)| Some((e.finished?, id.clone())))
        .collect();
    if with_result.len() <= keep {
        return;
    }
    with_result.sort();
    for (_, id) in &with_result[..with_result.len() - keep] {
        if let Some(entry) = entries.get_mut(id) {
            entry.result = None;
        }
    }
}
