//! Splits a track into stems by running Demucs through `scripts/media/stems.py`, on the CPU.
//! Each job gets a folder of its own, which is removed afterwards.

use std::fs::File;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Bytes;
use tokio::process::Command;
use tokio::sync::Semaphore;

use super::child_run;
use super::music::Format;
use super::music_loop::{self, Pcm};
use super::video_convert::Ffmpeg;
use crate::config::StemsConfig;

/// The stems a track is split into, as clients name them.
pub(crate) const STEMS: [&str; 4] = ["vocals", "drums", "bass", "other"];
/// The name of the model that splits.
pub(crate) const MODEL: &str = "htdemucs";
/// The license Demucs is released under.
pub(crate) const LICENSE: &str = "MIT";

/// Demucs uses the cores it is given, so a second job beside it would only slow both.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);

/// The finished files of one job, in the order of [`STEMS`].
pub(crate) type StemFiles = [Bytes; 4];

/// The arguments for `stems.py`, after the script's own path.
pub(super) fn script_args(config: &StemsConfig, input: &Path, folder: &Path) -> Vec<String> {
    vec![
        "--input".into(),
        input.display().to_string(),
        "--out-dir".into(),
        folder.display().to_string(),
        "--threads".into(),
        config.threads.to_string(),
    ]
}

/// Split `track` into its stems, as `format`. `None` if `cancel` was set. `stage` is told
/// what is going on.
pub(crate) async fn split(
    config: &StemsConfig,
    ffmpeg: &Ffmpeg,
    track: &Pcm,
    format: Format,
    cancel: &AtomicBool,
    stage: impl Fn(&str),
) -> Result<Option<StemFiles>> {
    let _turn = ONE_AT_A_TIME.acquire().await?;
    let folder = std::env::temp_dir().join(format!("inferix-stems-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir(&folder).await?;
    let result = split_in(&folder, config, ffmpeg, track, format, cancel, stage).await;
    if let Err(error) = tokio::fs::remove_dir_all(&folder).await {
        tracing::warn!(%error, "could not remove the stems job's folder");
    }
    result
}

async fn split_in(
    folder: &Path,
    config: &StemsConfig,
    ffmpeg: &Ffmpeg,
    track: &Pcm,
    format: Format,
    cancel: &AtomicBool,
    stage: impl Fn(&str),
) -> Result<Option<StemFiles>> {
    stage("splitting");
    let input = folder.join("input.wav");
    tokio::fs::write(&input, music_loop::write(track)).await?;
    let command = command(config, folder, &input)?;
    let limit = Duration::from_secs(config.timeout_secs);
    let log = folder.join("output.log");
    if !child_run::finished(command, "stem splitter", &log, limit, cancel).await? {
        return Ok(None);
    }

    if format == Format::Ogg {
        stage("encoding");
    }
    let mut files = Vec::with_capacity(STEMS.len());
    for stem in STEMS {
        let wav = tokio::fs::read(folder.join(format!("{stem}.wav")))
            .await
            .with_context(|| format!("the stem splitter wrote no {stem}"))?;
        files.push(match format {
            Format::Wav => Bytes::from(wav),
            Format::Ogg => ffmpeg.to_ogg_audio(wav.into()).await?,
        });
    }
    Ok(files.try_into().ok())
}

fn command(config: &StemsConfig, folder: &Path, input: &Path) -> Result<Command> {
    let python = config.python.as_deref().context("python is not set")?;
    let weights = config
        .model_dir
        .as_deref()
        .context("model_dir is not set")?;
    // The script is named from the server's folder; the program starts in the job's.
    let script = std::path::absolute(&config.script)?;
    let said = File::create(folder.join("output.log"))?;
    let mut command = child_run::command(python);
    command
        // The weights are on disk already, and a saved Hugging Face token is not ours to send.
        .env("HF_HOME", weights)
        .env("HF_HUB_OFFLINE", "1")
        .env("HF_HUB_DISABLE_IMPLICIT_TOKEN", "1")
        .arg("-I")
        .arg(script)
        .args(script_args(config, input, folder))
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(said.try_clone()?)
        .stderr(said)
        .kill_on_drop(true);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> StemsConfig {
        StemsConfig {
            python: Some("python".into()),
            model_dir: Some("weights".into()),
            threads: 6,
            ..StemsConfig::default()
        }
    }

    #[test]
    fn the_script_is_told_where_to_read_and_write_and_how_many_cores_to_use() {
        let args = script_args(&config(), Path::new("in.wav"), Path::new("job"));
        assert_eq!(
            args,
            ["--input", "in.wav", "--out-dir", "job", "--threads", "6"]
        );
    }

    #[test]
    fn the_splitter_runs_offline_and_without_a_hugging_face_token() {
        let folder = std::env::temp_dir().join(format!("inferix-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let command = command(&config(), &folder, &folder.join("in.wav")).unwrap();
        let env: std::collections::HashMap<_, _> = command
            .as_std()
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
            .collect();
        drop(command);
        let _ = std::fs::remove_dir_all(&folder);

        assert_eq!(env["HF_HUB_OFFLINE"], "1");
        assert_eq!(env["HF_HUB_DISABLE_IMPLICIT_TOKEN"], "1");
        assert_eq!(env["HF_HOME"], "weights");
        assert!(!env.contains_key("HF_TOKEN"));
    }
}
