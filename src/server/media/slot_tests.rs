use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use futures::future::BoxFuture;
use futures::FutureExt;

use super::slot::{ChatGate, GpuHost, GpuSlot, Wait};
use crate::config::MediaModel;

const QUIET: Duration = Duration::from_secs(60);

/// Records what the slot asks for.
#[derive(Default)]
struct Host {
    events: Mutex<Vec<String>>,
    replies: AtomicI64,
    media_fails: AtomicBool,
    media_dies: AtomicBool,
    llm_fails: AtomicBool,
}

impl Host {
    fn note(&self, event: impl Into<String>) {
        self.events.lock().unwrap().push(event.into());
    }

    fn events(&self) -> Vec<String> {
        std::mem::take(&mut self.events.lock().unwrap())
    }
}

impl GpuHost for Host {
    type Process = String;

    fn chat_replies(&self) -> i64 {
        self.replies.load(Ordering::SeqCst)
    }

    fn stop_llm(&self) -> BoxFuture<'_, ()> {
        async { self.note("stop llm") }.boxed()
    }

    fn restore_llm(&self) -> BoxFuture<'_, Result<()>> {
        async {
            self.note("restore llm");
            match self.llm_fails.load(Ordering::SeqCst) {
                true => Err(anyhow!("no llm")),
                false => Ok(()),
            }
        }
        .boxed()
    }

    fn start_media<'a>(&'a self, model: &'a MediaModel) -> BoxFuture<'a, Result<String>> {
        async move {
            self.note(format!("start {}", model.name));
            match self.media_fails.load(Ordering::SeqCst) {
                true => Err(anyhow!("bad model")),
                false => Ok(model.name.clone()),
            }
        }
        .boxed()
    }

    fn stop_media<'a>(&'a self, process: String) -> BoxFuture<'a, ()> {
        async move { self.note(format!("stop {process}")) }.boxed()
    }

    fn media_alive<'a>(&'a self, _: &'a String) -> BoxFuture<'a, bool> {
        async { !self.media_dies.load(Ordering::SeqCst) }.boxed()
    }
}

fn model(name: &str) -> MediaModel {
    MediaModel {
        name: name.into(),
        ..MediaModel::default()
    }
}

fn slot() -> (Arc<AtomicBool>, GpuSlot<String>) {
    let switching = Arc::new(AtomicBool::new(false));
    (Arc::clone(&switching), GpuSlot::new(switching))
}

async fn run(slot: &GpuSlot<String>, host: &Host, name: &str) -> Result<String> {
    slot.run(host, &model(name), |p| {
        let p = p.clone();
        async move { Ok(p) }.boxed()
    })
    .await
}

#[tokio::test]
async fn the_first_job_takes_the_gpu_and_later_ones_reuse_the_model() {
    let (switching, slot) = slot();
    let host = Host::default();

    assert_eq!(run(&slot, &host, "klein").await.unwrap(), "klein");
    assert_eq!(host.events(), ["stop llm", "start klein"]);
    assert!(!switching.load(Ordering::SeqCst));

    run(&slot, &host, "klein").await.unwrap();
    assert!(host.events().is_empty());

    run(&slot, &host, "ideogram").await.unwrap();
    assert_eq!(host.events(), ["stop klein", "start ideogram"]);
    assert_eq!(slot.image_model().as_deref(), Some("ideogram"));
}

#[tokio::test(start_paused = true)]
async fn chat_takes_the_gpu_back_only_after_the_quiet_period() {
    let (_, slot) = slot();
    let host = Host::default();
    assert_eq!(slot.chat_gate(QUIET), ChatGate::Serve);

    run(&slot, &host, "klein").await.unwrap();
    assert_eq!(slot.chat_gate(QUIET), ChatGate::Busy(Wait::Quiet(QUIET)));

    tokio::time::advance(QUIET).await;
    assert_eq!(slot.chat_gate(QUIET), ChatGate::Reclaim);

    host.events();
    drop(slot.release(&host).await);
    assert_eq!(host.events(), ["stop klein"]);
    assert_eq!(slot.chat_gate(QUIET), ChatGate::Serve);
}

#[tokio::test(start_paused = true)]
async fn a_job_waits_for_the_chat_reply_and_new_chats_are_held_back() {
    let (_, slot) = slot();
    let slot = Arc::new(slot);
    let host = Arc::new(Host::default());
    host.replies.store(1, Ordering::SeqCst);

    let job = tokio::spawn({
        let (slot, host) = (Arc::clone(&slot), Arc::clone(&host));
        async move { run(&slot, &host, "klein").await }
    });
    tokio::time::sleep(Duration::from_secs(5)).await;

    assert!(host.events().is_empty(), "the reply must not be cut off");
    assert_eq!(
        slot.chat_gate(Duration::ZERO),
        ChatGate::Busy(Wait::Jobs(1))
    );

    host.replies.store(0, Ordering::SeqCst);
    job.await.unwrap().unwrap();
    assert_eq!(host.events(), ["stop llm", "start klein"]);
}

#[tokio::test]
async fn a_failed_image_start_brings_the_language_model_back() {
    let (switching, slot) = slot();
    let host = Host::default();
    host.media_fails.store(true, Ordering::SeqCst);

    assert!(run(&slot, &host, "klein").await.is_err());

    assert_eq!(host.events(), ["stop llm", "start klein", "restore llm"]);
    assert_eq!(slot.chat_gate(QUIET), ChatGate::Serve);
    assert!(!switching.load(Ordering::SeqCst));
}

#[tokio::test]
async fn if_neither_starts_a_chat_request_tries_again_and_so_can_a_job() {
    let (_, slot) = slot();
    let host = Host::default();
    host.media_fails.store(true, Ordering::SeqCst);
    host.llm_fails.store(true, Ordering::SeqCst);
    assert!(run(&slot, &host, "klein").await.is_err());

    assert_eq!(slot.chat_gate(Duration::ZERO), ChatGate::Reclaim);

    host.media_fails.store(false, Ordering::SeqCst);
    assert_eq!(run(&slot, &host, "klein").await.unwrap(), "klein");
}

async fn failing_job(slot: &GpuSlot<String>, host: &Host, name: &str) -> Result<()> {
    slot.run(host, &model(name), |_| {
        async { Err(anyhow!("connection reset")) }.boxed()
    })
    .await
}

/// `sd-server` reads the model on its first job, so a bad model file shows up
/// there, with the server still running.
#[tokio::test]
async fn a_model_whose_first_job_fails_gives_the_gpu_back() {
    let (switching, slot) = slot();
    let host = Host::default();

    assert!(failing_job(&slot, &host, "klein").await.is_err());

    assert_eq!(
        host.events(),
        ["stop llm", "start klein", "stop klein", "restore llm"]
    );
    assert_eq!(slot.image_model(), None);
    assert_eq!(slot.chat_gate(QUIET), ChatGate::Serve);
    assert!(!switching.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_model_that_has_worked_stays_loaded_after_a_failed_job() {
    let (_, slot) = slot();
    let host = Host::default();
    run(&slot, &host, "klein").await.unwrap();
    host.events();

    assert!(failing_job(&slot, &host, "klein").await.is_err());

    assert!(host.events().is_empty());
    assert_eq!(slot.image_model().as_deref(), Some("klein"));
}

/// A model switch holds the flag while it waits for the running image job.
#[tokio::test]
async fn a_job_leaves_a_switch_flag_it_did_not_take() {
    let (switching, slot) = slot();
    let host = Host::default();
    run(&slot, &host, "klein").await.unwrap();
    switching.store(true, Ordering::SeqCst);

    run(&slot, &host, "ideogram").await.unwrap();
    assert!(
        switching.load(Ordering::SeqCst),
        "cleared on a model change"
    );

    assert!(failing_job(&slot, &host, "klein").await.is_err());
    assert!(switching.load(Ordering::SeqCst), "cleared on a failure");
}

#[tokio::test]
async fn an_image_server_that_dies_during_a_job_is_replaced_by_the_language_model() {
    let (_, slot) = slot();
    let host = Host::default();
    run(&slot, &host, "klein").await.unwrap();
    host.events();
    host.media_dies.store(true, Ordering::SeqCst);

    assert!(failing_job(&slot, &host, "klein").await.is_err());
    assert_eq!(host.events(), ["stop klein", "restore llm"]);
    assert_eq!(slot.image_model(), None);
}
