use serde_json::{json, Value};

use super::failure::Cause;
use super::video::{prepare, VideoJob};
use super::video_continue::Reference;
use super::video_wire::{add_reference, job_id, report, submit_body, JobState};
use crate::config::{MediaConfig, MediaKind, MediaModel};

fn job(request: Value) -> VideoJob {
    let media = MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "ltx".into(),
            kind: MediaKind::Video,
            ..MediaModel::default()
        }],
        ..MediaConfig::default()
    };
    prepare(request.to_string().as_bytes(), &media, 5).expect("request must be accepted")
}

#[test]
fn the_submitted_body_carries_the_checked_settings() {
    let body = submit_body(&job(
        json!({"prompt": "a tavern", "frames": 25, "size": "640x352"}),
    ));

    assert_eq!(body["prompt"], "a tavern");
    assert_eq!(
        (body["width"].as_u64(), body["height"].as_u64()),
        (Some(640), Some(352))
    );
    assert_eq!(body["video_frames"], 25);
    assert_eq!(
        (body["fps"].as_u64(), body["seed"].as_u64()),
        (Some(24), Some(5))
    );
    assert_eq!(body["output_format"], "webm");
    assert_eq!(body["sample_params"]["sample_steps"], 8);
    assert_eq!(body["sample_params"]["guidance"]["txt_cfg"], 1.0);
    assert!(body.get("init_image").is_none());
}

#[test]
fn a_starting_picture_is_sent_as_init_image() {
    let body = submit_body(&job(json!({"prompt": "x", "image": "aGk="})));

    assert_eq!(body["init_image"], "aGk=");
}

#[test]
fn an_end_picture_is_sent_as_end_image() {
    let body = submit_body(&job(
        json!({"prompt": "x", "image": "aGk=", "end_image": "Ynll"}),
    ));

    assert_eq!(body["end_image"], "Ynll");
    assert!(submit_body(&job(json!({"prompt": "x", "image": "aGk="})))
        .get("end_image")
        .is_none());
}

#[test]
fn reference_pictures_are_sent_as_ref_images() {
    let mut job = job(json!({"prompt": "x"}));
    assert!(submit_body(&job).get("ref_images").is_none());

    job.ref_images = vec!["aGk=".into(), "Ynll".into()];

    assert_eq!(submit_body(&job)["ref_images"], json!(["aGk=", "Ynll"]));
}

#[test]
fn the_end_of_an_earlier_clip_is_sent_as_a_reference_video() {
    let mut body = json!({});
    let mut reference = Reference {
        frames: vec!["MQ==".into(), "Mg==".into()],
        audio: None,
    };

    add_reference(&mut body, &reference);
    assert_eq!(body["ref_videos"], json!([["MQ==", "Mg=="]]));
    assert!(body.get("ref_video_audios").is_none());

    reference.audio = Some("d2F2".into());
    add_reference(&mut body, &reference);
    assert_eq!(body["ref_video_audios"], json!(["d2F2"]));
}

#[test]
fn only_plain_ids_are_accepted_for_a_url() {
    assert_eq!(job_id(&json!({"id": "a1-b_2"})), Some("a1-b_2"));
    assert_eq!(job_id(&json!({"id": "../v1/models"})), None);
    assert_eq!(job_id(&json!({"id": ""})), None);
    assert_eq!(job_id(&json!({})), None);
}

fn completed() -> Value {
    json!({
        "id": "j1", "status": "completed",
        "progress": {"completed": 8, "total": 8, "stage": "encoding", "unit": "steps",
                     "detail": "video", "elapsed_ms": 99},
        "result": {
            "b64_json": "AAAA", "fps": 24, "frame_count": 97,
            "mime_type": "video/webm", "output_format": "webm",
            "generation_info": "prompt=secret model=J:/private/ltx.gguf"
        }
    })
}

#[test]
fn a_finished_job_gives_the_clip_and_nothing_else() {
    let report = report(&completed()).unwrap();
    let clip = report.clip.unwrap();

    assert_eq!(report.state, JobState::Completed);
    assert_eq!(
        (clip.b64_json.as_str(), clip.fps, clip.frames),
        ("AAAA", 24, 97)
    );
    let shown = format!("{report:?}", report = (report.state, report.progress, clip));
    assert!(
        !shown.contains("private") && !shown.contains("secret"),
        "{shown}"
    );
}

#[test]
fn progress_keeps_the_stage_and_counts_only() {
    let progress = report(&completed()).unwrap().progress.unwrap();

    assert_eq!(
        progress,
        json!({"stage": "encoding", "completed": 8, "total": 8, "unit": "steps"})
    );
}

#[test]
fn the_states_of_sd_server_have_names_for_clients() {
    for (upstream, state, name) in [
        ("queued", JobState::Queued, "queued"),
        ("generating", JobState::Running, "running"),
        ("failed", JobState::Failed, "failed"),
        ("cancelled", JobState::Cancelled, "cancelled"),
    ] {
        let report = report(&json!({"status": upstream, "error": "J:/private/x"})).unwrap();
        assert_eq!(report.state, state);
        assert_eq!(state.as_str(), name);
        assert!(report.clip.is_none());
    }
    assert!(report(&json!({"status": "weird"})).is_err());
}

#[test]
fn a_completed_job_without_a_webm_is_an_error() {
    let mut job = completed();
    job["result"]["output_format"] = json!("avi");
    assert!(report(&job).is_err());
    let mut job = completed();
    job["result"]["b64_json"] = json!("");
    assert!(report(&job).is_err());
}

#[test]
fn a_schedule_goes_to_sd_server_only_when_the_job_has_one() {
    let mut job = prepare(br#"{"prompt":"x","seed":1}"#, &schedule_media(), 1).unwrap();
    assert!(submit_body(&job)["sample_params"]
        .get("custom_sigmas")
        .is_none());

    job.steps = 2;
    job.sigmas = Some(vec![1.0, 0.25, 0.0]);
    let body = submit_body(&job);
    assert_eq!(
        body["sample_params"]["custom_sigmas"],
        serde_json::json!([1.0, 0.25, 0.0])
    );
    assert_eq!(body["sample_params"]["sample_steps"], 2);
}

fn schedule_media() -> crate::config::MediaConfig {
    crate::config::MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![crate::config::MediaModel {
            name: "ltx".into(),
            kind: crate::config::MediaKind::Video,
            ..crate::config::MediaModel::default()
        }],
        ..crate::config::MediaConfig::default()
    }
}

#[test]
fn a_failed_job_keeps_its_cause_and_not_its_words() {
    let upstream = json!({"status": "failed", "error": {
        "code": "generation_failed",
        "message": "FFmpeg exited with status -1073740791 writing J:/private/clip.webm"}});

    let report = report(&upstream).unwrap();

    assert_eq!(report.failure, Some(Cause::ToolCrashed));
}

#[test]
fn a_failure_that_names_no_cause_has_none() {
    let upstream =
        json!({"status": "failed", "error": {"message": "generate_video returned no results"}});

    assert_eq!(report(&upstream).unwrap().failure, None);
}
