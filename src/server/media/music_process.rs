//! Makes one track with a model that is a program: ACE-Step through acestep.cpp, or MusicGen
//! through Python. Each track gets a folder of its own, which is removed afterwards.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use axum::body::Bytes;
use serde_json::{json, Value};
use tokio::process::Command;

use super::child_run;
use super::music::{Engine, MusicJob};
use crate::config::MusicConfig;

/// Every WAV file starts with this.
const WAV_MAGIC: &[u8] = b"RIFF";

/// How a run ended, when it did not fail.
#[derive(Debug)]
pub(crate) enum Made {
    /// The finished file.
    Track(Bytes),
    Cancelled,
}

/// Make the track `job` asks for, as a WAV. Setting `cancel` stops the program that is
/// running. `stage` is told what is going on. Not for Stable Audio, which has a worker.
pub(crate) async fn make(
    config: &MusicConfig,
    job: &MusicJob,
    cancel: &AtomicBool,
    stage: impl Fn(&str),
) -> Result<Made> {
    let folder = std::env::temp_dir().join(format!("inferix-music-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir(&folder).await?;
    let run = Run {
        folder: &folder,
        cancel,
    };
    let result = match job.engine {
        Engine::AceXl => run.ace(config, job, &config.ace.xl, &stage).await,
        Engine::Ace => run.ace(config, job, &config.ace.standard, &stage).await,
        Engine::MusicGen => run.musicgen(config, job, &stage).await,
        Engine::StableAudio => Err(anyhow::anyhow!("Stable Audio is not run as a program")),
    };
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
        tracing::warn!(%error, "could not remove the music job's folder");
    }
    result
}

/// What `ace-lm` is asked for. It answers with a composition for `ace-synth` to render.
pub(super) fn request_for_composer(job: &MusicJob, lm: &str) -> Value {
    json!({
        "caption": job.prompt,
        "lyrics": job.lyrics.as_deref().unwrap_or("[Instrumental]"),
        "duration": job.generated_seconds(),
        "seed": job.seed,
        "lm_model": lm,
    })
}

/// The one file in `folder` with the extension `extension`, leaving aside those named in
/// `except`. The programs choose their own output names.
pub(super) fn single_file_with(folder: &Path, extension: &str, except: &[&str]) -> Result<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let wanted = path.extension().is_some_and(|e| e == extension)
            && !except.iter().any(|name| path.ends_with(name));
        if wanted {
            found.push(path);
        }
    }
    match found.as_slice() {
        [file] => Ok(file.clone()),
        _ => bail!("expected one .{extension} file, found {}", found.len()),
    }
}

/// One track's folder and cancellation flag.
struct Run<'a> {
    folder: &'a Path,
    cancel: &'a AtomicBool,
}

impl Run<'_> {
    async fn ace(
        &self,
        config: &MusicConfig,
        job: &MusicJob,
        renderer: &str,
        stage: &impl Fn(&str),
    ) -> Result<Made> {
        let ace = &config.ace;
        let bin = ace.bin_dir.as_deref().context("bin_dir is not set")?;
        let weights = ace.model_dir.as_deref().context("model_dir is not set")?;
        let limit = Duration::from_secs(ace.timeout_secs);
        let program = |name: &str, request: &Path| {
            let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let mut command = child_run::command(&bin.join(file));
            command
                .arg("--models")
                .arg(weights)
                .arg("--request")
                .arg(request)
                .arg("--device")
                .arg(&ace.device);
            command
        };

        stage("composing");
        let request = self.folder.join("request.json");
        write_json(&request, &request_for_composer(job, &ace.lm)).await?;
        let composer = program("ace-lm", &request);
        if !self.finished(composer, "music composer", limit).await? {
            return Ok(Made::Cancelled);
        }
        let composed = single_file_with(self.folder, "json", &["request.json"])
            .context("the music composer wrote no composition")?;
        let mut composition: Value = serde_json::from_slice(&tokio::fs::read(&composed).await?)?;
        composition["synth_model"] = json!(renderer);
        composition["output_format"] = json!("wav16");
        write_json(&composed, &composition).await?;

        stage("rendering");
        let synth = program("ace-synth", &composed);
        if !self.finished(synth, "music renderer", limit).await? {
            return Ok(Made::Cancelled);
        }
        let track = single_file_with(self.folder, "wav", &[])
            .context("the music renderer wrote no track")?;
        read_wav(&track).await
    }

    async fn musicgen(
        &self,
        config: &MusicConfig,
        job: &MusicJob,
        stage: &impl Fn(&str),
    ) -> Result<Made> {
        let settings = &config.musicgen;
        let python = settings.python.as_deref().context("python is not set")?;
        let weights = settings
            .model_dir
            .as_deref()
            .context("model_dir is not set")?;
        stage("making the track");
        let request = self.folder.join("request.json");
        let track = self.folder.join("out.wav");
        let asked = json!({
            "prompt": job.prompt, "duration_seconds": job.generated_seconds(), "seed": job.seed,
        });
        write_json(&request, &asked).await?;
        // The script is named from the server's folder; the program starts in the job's.
        let script = std::path::absolute(&settings.script)?;
        let mut command = child_run::command(python);
        command
            .env("HF_HOME", self.folder)
            .env("HF_HUB_OFFLINE", "1")
            .arg("-I")
            .arg(script)
            .arg("--model-dir")
            .arg(weights)
            .arg("--request")
            .arg(&request)
            .arg("--out")
            .arg(&track);
        let limit = Duration::from_secs(settings.timeout_secs);
        if !self.finished(command, "MusicGen script", limit).await? {
            return Ok(Made::Cancelled);
        }
        read_wav(&track).await
    }

    async fn finished(&self, mut command: Command, what: &str, limit: Duration) -> Result<bool> {
        let log = self.folder.join("output.log");
        let said = File::create(&log)?;
        command
            .current_dir(self.folder)
            .stdin(Stdio::null())
            .stdout(said.try_clone()?)
            .stderr(said)
            .kill_on_drop(true);
        child_run::finished(command, what, &log, limit, self.cancel).await
    }
}

async fn write_json(path: &Path, value: &Value) -> Result<()> {
    tokio::fs::write(path, serde_json::to_vec(value)?).await?;
    Ok(())
}

async fn read_wav(path: &Path) -> Result<Made> {
    let track = tokio::fs::read(path)
        .await
        .context("no track was written")?;
    if !track.starts_with(WAV_MAGIC) {
        bail!("the track is not a WAV file");
    }
    Ok(Made::Track(track.into()))
}
