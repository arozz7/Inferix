//! Who has the GPU: the language model, or an image model.
//!
//! Image jobs run one at a time. The first one stops llama-server and starts `sd-server`;
//! the image model then stays loaded until a chat request takes the GPU back, which it may
//! once no image job is waiting and none has run for the quiet period.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use futures::future::BoxFuture;
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::Instant;

use crate::config::MediaModel;

/// Pause between looks at whether the chat replies have finished.
const IDLE_CHECK: Duration = Duration::from_millis(200);

/// What the slot needs from the rest of the server, so that tests can stand in for it.
pub(crate) trait GpuHost: Send + Sync {
    /// A running image server.
    type Process: Send + Sync;

    /// Chat replies being generated now.
    fn chat_replies(&self) -> i64;
    /// Stop llama-server. Does nothing if it is not running.
    fn stop_llm(&self) -> BoxFuture<'_, ()>;
    /// Start llama-server again with the model it had.
    fn restore_llm(&self) -> BoxFuture<'_, Result<()>>;
    /// Start the image server for `model`.
    fn start_media<'a>(&'a self, model: &'a MediaModel) -> BoxFuture<'a, Result<Self::Process>>;
    /// Stop an image server and wait until it has gone.
    fn stop_media<'a>(&'a self, process: Self::Process) -> BoxFuture<'a, ()>;
    /// Is the image server still running?
    fn media_alive<'a>(&'a self, process: &'a Self::Process) -> BoxFuture<'a, bool>;
}

/// What to do with a chat request.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ChatGate {
    /// The language model has the GPU.
    Serve,
    /// Image work has the GPU; the client should try again.
    Busy(Wait),
    /// The image model is idle; start the language model again.
    Reclaim,
}

/// What a chat request is waiting for while image work has the GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wait {
    /// This many jobs are waiting or running.
    Jobs(usize),
    /// No job is left; this much of the quiet period remains.
    Quiet(Duration),
}

/// The loaded image model's name and its server.
pub(crate) type Loaded<P> = Option<(String, P)>;

/// The state of the GPU.
pub(crate) struct GpuSlot<P> {
    /// The server's "model switch in progress" flag.
    switching: Arc<AtomicBool>,
    /// Gives image jobs their turn, in order of arrival.
    queue: Mutex<()>,
    loaded: Mutex<Loaded<P>>,
    /// Name of the loaded image model, readable without waiting for a job.
    name: StdMutex<Option<String>>,
    /// llama-server has been stopped for image work.
    media_held: AtomicBool,
    /// Image jobs waiting or running.
    pending: AtomicUsize,
    last_job: StdMutex<Instant>,
}

impl<P: Send + Sync> GpuSlot<P> {
    pub(crate) fn new(switching: Arc<AtomicBool>) -> Self {
        Self {
            switching,
            queue: Mutex::new(()),
            loaded: Mutex::new(None),
            name: StdMutex::new(None),
            media_held: AtomicBool::new(false),
            pending: AtomicUsize::new(0),
            last_job: StdMutex::new(Instant::now()),
        }
    }

    /// The image model that is loaded, if one is.
    pub(crate) fn image_model(&self) -> Option<String> {
        self.name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// What a chat request arriving now should do.
    pub(crate) fn chat_gate(&self, quiet: Duration) -> ChatGate {
        let held = self.media_held.load(Ordering::SeqCst);
        let jobs = self.pending.load(Ordering::SeqCst);
        if !held && jobs == 0 {
            return ChatGate::Serve;
        }
        let since = self
            .last_job
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed();
        if jobs > 0 {
            return ChatGate::Busy(Wait::Jobs(jobs));
        }
        if since < quiet {
            return ChatGate::Busy(Wait::Quiet(quiet - since));
        }
        ChatGate::Reclaim
    }

    /// Run one image job on `model`, taking the GPU first if need be.
    pub(crate) async fn run<H, T, F>(&self, host: &H, model: &MediaModel, job: F) -> Result<T>
    where
        H: GpuHost<Process = P>,
        F: for<'a> FnOnce(&'a P) -> BoxFuture<'a, Result<T>>,
    {
        let _pending = PendingJob::new(self);
        let _turn = self.queue.lock().await;

        let (mut loaded, mut flag) = loop {
            // The switch flag is taken before the lock: a model switch holds the flag
            // while it waits for the lock.
            let flag = match self.image_model() {
                Some(_) => None,
                None => Some(self.claim_switching(host).await),
            };
            let loaded = self.loaded.lock().await;
            if flag.is_some() || loaded.is_some() {
                break (loaded, flag);
            }
        };

        let fresh = loaded.as_ref().is_none_or(|(name, _)| *name != model.name);
        if fresh {
            flag = flag.or_else(|| SwitchFlag::take(&self.switching));
            match loaded.take() {
                Some((_, process)) => host.stop_media(process).await,
                None => host.stop_llm().await,
            }
            self.set_name(None);
            self.media_held.store(true, Ordering::SeqCst);
            match host.start_media(model).await {
                Ok(process) => {
                    *loaded = Some((model.name.clone(), process));
                    self.set_name(Some(model.name.clone()));
                }
                Err(error) => {
                    self.give_back(host).await;
                    return Err(error.context("the media model did not start"));
                }
            }
        }
        drop(flag);

        let Some((_, process)) = loaded.as_ref() else {
            anyhow::bail!("no media model is loaded");
        };
        let result = job(process).await;
        // `sd-server` reads the model on its first job, so a server that has never
        // answered one is not worth keeping, running or not.
        if result.is_err() && (fresh || !host.media_alive(process).await) {
            let _flag = SwitchFlag::take(&self.switching);
            if let Some((_, process)) = loaded.take() {
                host.stop_media(process).await;
            }
            self.set_name(None);
            self.give_back(host).await;
        }
        result
    }

    /// Stop the image server so that a language model can be started. The returned
    /// guard keeps image jobs out until it is dropped.
    pub(crate) async fn release<H>(&self, host: &H) -> MutexGuard<'_, Loaded<P>>
    where
        H: GpuHost<Process = P>,
    {
        let mut loaded = self.loaded.lock().await;
        if let Some((_, process)) = loaded.take() {
            host.stop_media(process).await;
        }
        self.set_name(None);
        self.media_held.store(false, Ordering::SeqCst);
        loaded
    }

    /// Start the language model again. If that fails the GPU stays marked as taken, so
    /// that the next chat request tries once more.
    async fn give_back<H>(&self, host: &H)
    where
        H: GpuHost<Process = P>,
    {
        match host.restore_llm().await {
            Ok(()) => self.media_held.store(false, Ordering::SeqCst),
            Err(error) => {
                tracing::error!(error = %format!("{error:#}"), "language model did not start again");
            }
        }
    }

    /// Wait until no chat reply is being generated and take the switch flag.
    async fn claim_switching<H>(&self, host: &H) -> SwitchFlag
    where
        H: GpuHost<Process = P>,
    {
        loop {
            if host.chat_replies() == 0 {
                if let Some(flag) = SwitchFlag::take(&self.switching) {
                    // A request may have started between the two checks.
                    if host.chat_replies() == 0 {
                        return flag;
                    }
                }
            }
            tokio::time::sleep(IDLE_CHECK).await;
        }
    }

    fn set_name(&self, name: Option<String>) {
        *self.name.lock().unwrap_or_else(PoisonError::into_inner) = name;
    }
}

/// Holds the "switch in progress" flag; dropping it clears the flag.
struct SwitchFlag(Arc<AtomicBool>);

impl SwitchFlag {
    /// Set the flag, unless someone else holds it: only its holder may clear it.
    fn take(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
            .then(|| Self(Arc::clone(flag)))
    }
}

impl Drop for SwitchFlag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Counts a job as waiting or running; the quiet period starts when it is dropped.
struct PendingJob<'a, P> {
    slot: &'a GpuSlot<P>,
}

impl<'a, P> PendingJob<'a, P> {
    fn new(slot: &'a GpuSlot<P>) -> Self {
        slot.pending.fetch_add(1, Ordering::SeqCst);
        Self { slot }
    }
}

impl<P> Drop for PendingJob<'_, P> {
    fn drop(&mut self) {
        *self
            .slot
            .last_job
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
        self.slot.pending.fetch_sub(1, Ordering::SeqCst);
    }
}
