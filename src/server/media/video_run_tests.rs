use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::video::{prepare, VideoJob};
use super::video_jobs::VideoJobs;
use super::video_run::{drive, Ended, Timing, VideoApi};
use super::video_wire::JobState;
use crate::config::{MediaConfig, MediaKind, MediaModel};

/// An `sd-server` that answers from a list.
struct Fake {
    answers: Mutex<VecDeque<Value>>,
    cancels: Mutex<u32>,
    fail_submit: bool,
}

impl Fake {
    fn new(answers: Vec<Value>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            cancels: Mutex::new(0),
            fail_submit: false,
        }
    }
}

impl VideoApi for Fake {
    async fn submit(&self, _body: &Value) -> Result<String> {
        if self.fail_submit {
            bail!("refused");
        }
        Ok("up1".into())
    }

    async fn poll(&self, _id: &str) -> Result<Value> {
        let mut answers = self.answers.lock().unwrap();
        // The last answer repeats.
        Ok(if answers.len() > 1 {
            answers.pop_front().unwrap()
        } else {
            answers.front().cloned().unwrap()
        })
    }

    async fn cancel(&self, _id: &str) -> Result<()> {
        *self.cancels.lock().unwrap() += 1;
        Ok(())
    }
}

fn timing() -> Timing {
    Timing {
        poll_every: Duration::from_millis(1),
        give_up_after: Duration::from_secs(5),
    }
}

fn video_job() -> VideoJob {
    let media = MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "ltx".into(),
            kind: MediaKind::Video,
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    };
    prepare(br#"{"prompt":"x"}"#, &media, 1).unwrap()
}

fn running(done: u64) -> Value {
    json!({"status": "generating",
           "progress": {"stage": "sampling", "completed": done, "total": 8, "unit": "steps"}})
}

fn completed() -> Value {
    json!({"status": "completed", "result": {
        "b64_json": "AQID", "fps": 24, "frame_count": 97, "output_format": "webm",
        "generation_info": "model=J:/private/ltx.gguf"}})
}

async fn run(fake: &Fake, cancel_first: bool) -> (Result<Ended>, VideoJobs, String) {
    let jobs = VideoJobs::new("vid", Duration::from_secs(60));
    let (id, cancel) = jobs.create((&video_job()).into(), 0).unwrap();
    cancel.store(cancel_first, Ordering::SeqCst);
    let ended = drive(fake, &jobs, &id, &json!({}), &cancel, timing()).await;
    (ended, jobs, id)
}

#[tokio::test]
async fn a_job_that_completes_gives_the_decoded_clip() {
    let fake = Fake::new(vec![running(3), running(7), completed()]);

    let (ended, jobs, id) = run(&fake, false).await;

    match ended.unwrap() {
        Ended::Clip(bytes) => assert_eq!(&bytes[..], &[1, 2, 3]),
        other => panic!("expected a clip, got {other:?}"),
    }
    assert_eq!(jobs.get(&id).unwrap().state, JobState::Running);
    assert_eq!(
        jobs.get(&id).unwrap().progress.unwrap()["stage"],
        json!("sampling")
    );
}

#[tokio::test]
async fn a_failed_job_is_an_error_that_names_no_file() {
    let fake = Fake::new(vec![
        json!({"status": "failed", "error": "J:/private/x not found"}),
    ]);

    let (ended, _, _) = run(&fake, false).await;

    let message = format!("{:#}", ended.unwrap_err());
    assert!(!message.contains("private"), "{message}");
}

#[tokio::test]
async fn a_failure_with_a_known_cause_says_so_without_its_words() {
    let fake = Fake::new(vec![json!({"status": "failed", "error": {
        "message": "ggml_vulkan: ErrorOutOfDeviceMemory for J:/private/model.gguf"}})]);

    let (ended, _, _) = run(&fake, false).await;

    let message = format!("{:#}", ended.unwrap_err());
    assert!(message.contains("out of memory"), "{message}");
    assert!(!message.contains("private"), "{message}");
}

#[tokio::test]
async fn a_cancel_is_passed_on_and_ends_the_job_as_cancelled() {
    let fake = Fake::new(vec![running(2), json!({"status": "cancelled"})]);

    let (ended, _, _) = run(&fake, true).await;

    assert!(matches!(ended.unwrap(), Ended::Cancelled));
    assert_eq!(*fake.cancels.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_job_cancelled_while_waiting_never_reaches_sd_server() {
    let jobs = VideoJobs::new("vid", Duration::from_secs(60));
    let (id, cancel) = jobs.create((&video_job()).into(), 0).unwrap();
    jobs.cancel(&id);
    let mut fake = Fake::new(vec![completed()]);
    fake.fail_submit = true;

    let ended = drive(&fake, &jobs, &id, &json!({}), &cancel, timing()).await;

    assert!(matches!(ended.unwrap(), Ended::Cancelled));
}

#[tokio::test]
async fn a_refused_submission_is_an_error() {
    let mut fake = Fake::new(vec![completed()]);
    fake.fail_submit = true;

    let (ended, _, _) = run(&fake, false).await;

    assert!(ended.is_err());
}

#[tokio::test]
async fn a_job_that_outlasts_the_limit_is_stopped_and_reported() {
    let fake = Fake::new(vec![running(1), json!({"status": "cancelled"})]);
    let jobs = VideoJobs::new("vid", Duration::from_secs(60));
    let (id, cancel) = jobs.create((&video_job()).into(), 0).unwrap();
    let timing = Timing {
        poll_every: Duration::from_millis(1),
        give_up_after: Duration::ZERO,
    };

    let ended = drive(&fake, &jobs, &id, &json!({}), &cancel, timing).await;

    assert!(ended.is_err());
    assert_eq!(*fake.cancels.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_clip_that_is_not_base64_is_an_error() {
    let bad = json!({"status": "completed", "result": {
        "b64_json": "***", "output_format": "webm"}});

    let (ended, _, _) = run(&Fake::new(vec![bad]), false).await;

    assert!(ended.is_err());
}
