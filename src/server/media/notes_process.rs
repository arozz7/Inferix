//! Runs `scripts/media/notes.py`: Basic Pitch to hear the notes in a track, and a SoundFont
//! player to play notes back. Both on the CPU, each run in a folder of its own.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Semaphore;

use super::child_run;
use super::music_loop::{self, Pcm};
use super::notes_patch::{Note, Part, Window};
use crate::config::NotesConfig;

/// The name of the model that transcribes.
pub(crate) const MODEL: &str = "basic-pitch";
/// The license Basic Pitch is released under.
pub(crate) const LICENSE: &str = "Apache-2.0";
/// What can be listened for in a track.
pub(crate) const PARTS: [&str; 3] = ["melody", "bass", "all"];

/// The largest MIDI file that is read.
pub(crate) const MAX_MIDI_BYTES: usize = 1 << 20;

static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);

/// An estimate of a recording's beats, in seconds from its start. The bar lines are a guess:
/// bars are taken as four beats long.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Tempo {
    pub bpm: f64,
    pub beats_per_bar: u32,
    pub beats: Vec<f64>,
    pub downbeats: Vec<f64>,
    pub estimated: bool,
}

/// What the script writes: the notes, and the tempo when it could find one.
#[derive(Deserialize)]
struct Transcript {
    notes: Vec<Note>,
    #[serde(default)]
    tempo: Option<Tempo>,
}

/// The notes and the tempo in the script's answer.
pub(crate) fn read_transcript(json: &[u8]) -> Result<(Vec<Note>, Option<Tempo>)> {
    let transcript: Transcript =
        serde_json::from_slice(json).context("the notes could not be read")?;
    Ok((transcript.notes, transcript.tempo))
}

/// The notes heard in a track, the tempo (when there was a clear beat), and the same notes as
/// a MIDI file.
pub(crate) struct Heard {
    pub notes: Vec<Note>,
    pub tempo: Option<Tempo>,
    pub midi: Bytes,
}

/// Hear the notes of `part` in `track`.
pub(crate) async fn transcribe(config: &NotesConfig, track: &Pcm, part: &str) -> Result<Heard> {
    let _turn = ONE_AT_A_TIME.acquire().await?;
    let folder = JobFolder::new().await?;
    let input = folder.write("input.wav", music_loop::write(track)).await?;
    let (out, midi) = (
        folder.path.join("notes.json"),
        folder.path.join("notes.mid"),
    );
    let args = [
        "transcribe".into(),
        "--input".into(),
        input.display().to_string(),
        "--part".into(),
        part.to_string(),
        "--out".into(),
        out.display().to_string(),
        "--midi".into(),
        midi.display().to_string(),
    ];
    run(config, &folder.path, &args).await?;
    let notes = tokio::fs::read(&out)
        .await
        .context("no notes were written")?;
    let (notes, tempo) = read_transcript(&notes)?;
    Ok(Heard {
        notes,
        tempo,
        midi: tokio::fs::read(&midi)
            .await
            .context("no MIDI file was written")?
            .into(),
    })
}

/// The instruments of a MIDI file, as the JSON list of `tracks` that a request takes: the
/// notes in seconds, a drum part as `drums` and any other by its program number.
pub(crate) async fn midi_tracks(config: &NotesConfig, midi: Bytes) -> Result<String> {
    let _turn = ONE_AT_A_TIME.acquire().await?;
    let folder = JobFolder::new().await?;
    let input = folder.write("input.mid", midi.to_vec()).await?;
    let out = folder.path.join("tracks.json");
    let args = [
        "midi".into(),
        "--input".into(),
        input.display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ];
    run(config, &folder.path, &args).await?;
    tokio::fs::read_to_string(&out)
        .await
        .context("no tracks were written")
}

/// Play each part's notes with its voice (a General MIDI program, or a drum kit), mixed into
/// audio of the same shape as `like`.
pub(crate) async fn render(
    config: &NotesConfig,
    like: &Pcm,
    soundfont: &Path,
    window: Window,
    parts: Vec<Part>,
) -> Result<Pcm> {
    let _turn = ONE_AT_A_TIME.acquire().await?;
    let folder = JobFolder::new().await?;
    let tracks: Vec<_> = parts
        .into_iter()
        .map(|part| {
            json!({
                "bank": part.voice.bank,
                "program": part.voice.program,
                "notes": window.audible(part.notes),
            })
        })
        .collect();
    let request = json!({
        "rate": like.rate,
        "frames": like.samples.len() / usize::from(like.channels),
        "tracks": tracks,
    });
    let request = folder
        .write("request.json", serde_json::to_vec(&request)?)
        .await?;
    let out = folder.path.join("notes.wav");
    let args = [
        "render".into(),
        "--request".into(),
        request.display().to_string(),
        "--soundfont".into(),
        std::path::absolute(soundfont)?.display().to_string(),
        "--out".into(),
        out.display().to_string(),
    ];
    run(config, &folder.path, &args).await?;
    let wav = tokio::fs::read(&out)
        .await
        .context("no audio was written")?;
    music_loop::read(&wav)
}

async fn run(config: &NotesConfig, folder: &Path, args: &[String]) -> Result<()> {
    let python = config.python.as_deref().context("python is not set")?;
    // The script is named from the server's folder; the program starts in the job's.
    let script = std::path::absolute(&config.script)?;
    let log = folder.join("output.log");
    let said = File::create(&log)?;
    let mut command = child_run::command(python);
    command
        .arg("-I")
        .arg(script)
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(said.try_clone()?)
        .stderr(said)
        .kill_on_drop(true);
    let limit = Duration::from_secs(config.timeout_secs);
    // Nobody cancels these: they are over in seconds.
    child_run::finished(
        command,
        "notes script",
        &log,
        limit,
        &AtomicBool::new(false),
    )
    .await?;
    Ok(())
}

/// A folder for one run, removed when it is dropped, however the run ended.
struct JobFolder {
    path: PathBuf,
}

impl JobFolder {
    async fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("inferix-notes-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir(&path).await?;
        Ok(Self { path })
    }

    async fn write(&self, name: &str, content: Vec<u8>) -> Result<PathBuf> {
        let path = self.path.join(name);
        tokio::fs::write(&path, content).await?;
        Ok(path)
    }
}

impl Drop for JobFolder {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.path) {
            tracing::warn!(%error, "could not remove the notes job's folder");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transcript_has_the_notes_and_the_tempo() {
        let json = br#"{"notes": [{"start": 0.5, "end": 1.0, "pitch": 40, "velocity": 71}],
            "tempo": {"bpm": 120.0, "beats_per_bar": 4, "beats": [0.5, 1.0, 1.5, 2.0],
                      "downbeats": [0.5], "estimated": true}}"#;

        let (notes, tempo) = read_transcript(json).unwrap();

        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].pitch, 40);
        let tempo = tempo.unwrap();
        assert_eq!(tempo.bpm, 120.0);
        assert_eq!(tempo.downbeats, [0.5]);
        assert!(tempo.estimated);
    }

    #[test]
    fn a_recording_with_no_clear_beat_has_notes_and_no_tempo() {
        let (notes, tempo) = read_transcript(br#"{"notes": [], "tempo": null}"#).unwrap();

        assert!(notes.is_empty());
        assert_eq!(tempo, None);
        // A transcript that leaves the tempo out altogether means the same.
        assert_eq!(read_transcript(br#"{"notes": []}"#).unwrap().1, None);
    }

    #[test]
    fn something_that_is_not_a_transcript_is_an_error() {
        assert!(read_transcript(b"[]").is_err());
        assert!(read_transcript(b"nope").is_err());
    }
}
