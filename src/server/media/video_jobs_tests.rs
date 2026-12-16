use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::body::Bytes;
use serde_json::json;

use super::jobs::{CancelOutcome, Full};
use super::video::{prepare, VideoJob};
use super::video_jobs::{VideoDetails, VideoJobs};
use super::video_wire::JobState;
use crate::config::{MediaConfig, MediaKind, MediaModel};

fn job() -> VideoDetails {
    VideoDetails::from(&video_job())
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

fn jobs() -> VideoJobs {
    VideoJobs::new("vid", Duration::from_secs(3600))
}

#[test]
fn a_new_job_waits_and_remembers_what_was_asked() {
    let jobs = jobs();
    let (id, _) = jobs.create(job(), 100).unwrap();
    let info = jobs.get(&id).unwrap();

    assert_eq!(info.state, JobState::Queued);
    assert_eq!(
        (
            info.created,
            info.details.frames,
            info.details.model.as_str()
        ),
        (100, 97, "ltx")
    );
    assert!(id.starts_with("vid_"));
    assert!(jobs.get("vid_other").is_none());
}

#[test]
fn only_four_jobs_may_be_waiting_or_running() {
    let jobs = jobs();
    let ids: Vec<String> = (0..4).map(|_| jobs.create(job(), 0).unwrap().0).collect();

    assert_eq!(jobs.create(job(), 0).unwrap_err(), Full);
    jobs.finish(&ids[0], JobState::Failed, None, Some("x".into()));
    assert!(jobs.create(job(), 0).is_ok());
}

#[test]
fn a_finished_job_keeps_its_clip_and_progress_is_recorded() {
    let jobs = jobs();
    let (id, _) = jobs.create(job(), 0).unwrap();
    assert!(jobs.start(&id));
    jobs.progress(&id, Some(json!({"stage": "sampling"})));
    assert_eq!(
        jobs.get(&id).unwrap().progress.unwrap()["stage"],
        "sampling"
    );

    jobs.finish(
        &id,
        JobState::Completed,
        Some(Bytes::from_static(b"webm")),
        None,
    );

    assert_eq!(jobs.get(&id).unwrap().state, JobState::Completed);
    assert_eq!(&jobs.result(&id).unwrap()[..], b"webm");
}

#[test]
fn cancelling_a_waiting_job_ends_it_and_a_running_one_only_asks() {
    let jobs = jobs();
    let (waiting, flag) = jobs.create(job(), 0).unwrap();
    let (running, _) = jobs.create(job(), 0).unwrap();
    jobs.start(&running);

    assert_eq!(jobs.cancel(&waiting), CancelOutcome::Cancelled);
    assert!(flag.load(Ordering::SeqCst));
    assert_eq!(jobs.get(&waiting).unwrap().state, JobState::Cancelled);
    assert!(!jobs.start(&waiting));
    assert_eq!(jobs.cancel(&running), CancelOutcome::Requested);
    assert_eq!(jobs.get(&running).unwrap().state, JobState::Running);
    assert_eq!(jobs.cancel("vid_none"), CancelOutcome::Unknown);
    assert_eq!(jobs.cancel(&waiting), CancelOutcome::Finished);
}

#[test]
fn only_the_newest_three_clips_are_kept() {
    let jobs = jobs();
    let ids: Vec<String> = (0..4)
        .map(|_| {
            let (id, _) = jobs.create(job(), 0).unwrap();
            jobs.finish(
                &id,
                JobState::Completed,
                Some(Bytes::from_static(b"c")),
                None,
            );
            std::thread::sleep(Duration::from_millis(2));
            id
        })
        .collect();

    assert!(jobs.result(&ids[0]).is_none());
    assert_eq!(jobs.get(&ids[0]).unwrap().state, JobState::Completed);
    assert!(ids[1..].iter().all(|id| jobs.result(id).is_some()));
}

#[test]
fn a_finished_job_is_forgotten_after_the_keeping_time() {
    let jobs = VideoJobs::new("vid", Duration::from_millis(5));
    let (id, _) = jobs.create(job(), 0).unwrap();
    jobs.finish(
        &id,
        JobState::Completed,
        Some(Bytes::from_static(b"c")),
        None,
    );

    std::thread::sleep(Duration::from_millis(20));

    assert!(jobs.get(&id).is_none());
}
