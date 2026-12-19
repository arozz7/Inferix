//! Runs `scripts/media/qwen_tts.py` once for a line. Each line gets a folder of its own,
//! which is removed afterwards.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Bytes;
use serde_json::{json, Value};

use super::child_run;
use super::speech_voices as library;
use super::voice_design::{Mode, VoiceJob};
use crate::config::{MediaConfig, VoiceDesignConfig};

/// The request file the script reads: UTF-8 JSON, so that no text passes a command line.
/// `clip_wav` is the saved clip a `Clone` job speaks in.
pub(super) fn request_file(job: &VoiceJob, clip_wav: Option<&Path>) -> Value {
    let mut request = match &job.mode {
        Mode::Design { description, .. } => json!({"mode": "design", "description": description}),
        Mode::Clone { reference, .. } => json!({
            "mode": "clone",
            "ref_text": reference,
            "ref_audio": clip_wav.map(|wav| wav.display().to_string()),
        }),
    };
    request["text"] = json!(job.text);
    request["language"] = json!(job.language);
    request["seed"] = json!(job.seed);
    request
}

/// The line as a WAV. `None` if `cancel` was set.
pub(crate) async fn speak(
    media: &MediaConfig,
    job: &VoiceJob,
    cancel: &AtomicBool,
) -> Result<Option<Bytes>> {
    let folder = std::env::temp_dir().join(format!("inferix-voice-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir(&folder).await?;
    let result = speak_in(&folder, media, job, cancel).await;
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
        tracing::warn!(%error, "could not remove the voice job's folder");
    }
    result
}

async fn speak_in(
    folder: &Path,
    media: &MediaConfig,
    job: &VoiceJob,
    cancel: &AtomicBool,
) -> Result<Option<Bytes>> {
    let config = &media.voice_design;
    let clip = match &job.mode {
        Mode::Clone { voice, .. } => {
            let voices = media.speech.voices_dir.as_deref();
            let wav = voices.map(|dir| dir.join(format!("{voice}.wav")));
            Some(std::path::absolute(wav.context("voices_dir is not set")?)?)
        }
        Mode::Design { .. } => None,
    };
    let (request, output) = (folder.join("request.json"), folder.join("out.wav"));
    tokio::fs::write(&request, request_file(job, clip.as_deref()).to_string()).await?;
    let log = folder.join("output.log");
    let command = command(config, folder, &request, &output, &log)?;
    let limit = Duration::from_secs(config.timeout_secs);
    if !child_run::finished(command, "voice maker", &log, limit, cancel).await? {
        return Ok(None);
    }
    let sound = tokio::fs::read(&output)
        .await
        .context("the voice maker wrote no sound")?;
    Ok(Some(sound.into()))
}

fn command(
    config: &VoiceDesignConfig,
    folder: &Path,
    request: &Path,
    output: &Path,
    log: &Path,
) -> Result<tokio::process::Command> {
    let python = config.python.as_deref().context("python is not set")?;
    let models = config
        .model_dir
        .as_deref()
        .context("model_dir is not set")?;
    // Named from the server's folder, because the program starts in the job's.
    let script = std::path::absolute(&config.script)?;
    let models = std::path::absolute(models)?;
    let said = std::fs::File::create(log)?;
    let mut command = child_run::python(python, folder);
    command
        .arg(script)
        .arg("--request")
        .arg(request)
        .arg("--model-dir")
        .arg(models)
        .arg("--output")
        .arg(output)
        .stdout(said.try_clone()?)
        .stderr(said);
    Ok(command)
}

/// Keep a designed voice as the clip it was to be saved as, so that lines can be spoken in
/// it later and ZipVoice and Pocket TTS can use it too. Nothing happens for other jobs.
pub(crate) fn keep(media: &MediaConfig, job: &VoiceJob, wav: &[u8]) -> Result<()> {
    let Mode::Design {
        save_as: Some(name),
        ..
    } = &job.mode
    else {
        return Ok(());
    };
    let folder = media
        .speech
        .voices_dir
        .as_deref()
        .context("voices_dir is not set")?;
    library::save(folder, name, wav, &job.text).context("the voice could not be saved")
}
