//! Runs the speech program once for a request and returns the sound it wrote.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::process::Command;
use tokio::sync::Semaphore;

use super::speech::SpeechJob;
use crate::config::SpeechConfig;

/// Each run uses several processor threads, so requests take turns.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);

/// The sound file of one run, removed when the run is over or given up.
struct Output(PathBuf);

impl Drop for Output {
    fn drop(&mut self) {
        // Nothing to remove if the program failed before writing it.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Speak `job` and return it as a WAV file.
pub(crate) async fn speak(speech: &SpeechConfig, job: &SpeechJob) -> Result<Vec<u8>> {
    let program = speech
        .program
        .as_deref()
        .context("[media.speech] program is not set")?;
    // The program runs in the output folder, so its own path must not be relative.
    let program = std::path::absolute(program)?;

    let _turn = ONE_AT_A_TIME.acquire().await?;
    let folder = std::env::temp_dir().join("inferix-speech");
    tokio::fs::create_dir_all(&folder)
        .await
        .with_context(|| format!("failed to create {}", folder.display()))?;
    // A bare file name: the folder's path need not survive the system code page.
    let name = format!("{}.wav", uuid::Uuid::new_v4());
    let output = Output(folder.join(&name));

    // Dropping this future, on a timeout or a client gone, stops the program.
    let run = Command::new(&program)
        .args(job.args(speech, &name))
        .current_dir(&folder)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let limit = Duration::from_secs(speech.timeout_secs);
    let finished = tokio::time::timeout(limit, run)
        .await
        .with_context(|| format!("speech was not ready within {limit:?}"))?
        .with_context(|| format!("failed to start {}", program.display()))?;

    if !finished.status.success() {
        let log = String::from_utf8_lossy(&finished.stderr);
        tracing::warn!(output = %last_complaints(&log, &job.text), "speech program failed");
        bail!(
            "the speech program failed ({}); see the log",
            finished.status
        );
    }
    read_sound(&output.0).await
}

async fn read_sound(path: &Path) -> Result<Vec<u8>> {
    let sound = tokio::fs::read(path)
        .await
        .context("the speech program wrote no sound")?;
    if !is_wav(&sound) {
        bail!("the speech program wrote something that is not a WAV file");
    }
    Ok(sound)
}

/// A header and at least some sound.
fn is_wav(sound: &[u8]) -> bool {
    sound.len() > 44 && sound.starts_with(b"RIFF") && &sound[8..12] == b"WAVE"
}

/// The program's last few lines, without the ones that repeat what was to be said.
fn last_complaints(log: &str, text: &str) -> String {
    let mut lines: Vec<&str> = log
        .lines()
        .filter(|line| !line.trim().is_empty())
        // The program starts by printing its whole command line.
        .filter(|line| !line.contains("parse-options"))
        .collect();
    let start = lines.len().saturating_sub(3);
    lines.split_off(start).join(" | ").replace(text, "<input>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_file_is_told_from_anything_else() {
        let mut sound = b"RIFF\0\0\0\0WAVE".to_vec();
        assert!(!is_wav(&sound), "a header alone holds no sound");
        sound.resize(100, 0);
        assert!(is_wav(&sound));
        assert!(!is_wav(&[0; 100]));
        assert!(!is_wav(b""));
    }

    #[test]
    fn the_log_keeps_the_complaint_and_not_the_text() {
        let log = "x/parse-options.cc 'tts.exe' -- 'my secret'\n\n\
                   Failed to phonemize 'my secret'\nError in generating audio.\n";

        let kept = last_complaints(log, "my secret");

        assert_eq!(
            kept,
            "Failed to phonemize '<input>' | Error in generating audio."
        );
    }
}
