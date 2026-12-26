//! Note-by-note editing: `POST /v1/audio/midi` hears the notes in a track, and
//! `POST /v1/audio/notes` plays edited notes back into it. Both run on the CPU and answer
//! within seconds, so neither is a job.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;
use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use super::images::{error, read_parts};
use crate::config::{MediaConfig, NotesConfig};
use crate::server::media::failure::reason;
use crate::server::media::music::Format;
use crate::server::media::music_clip::MAX_SECONDS;
use crate::server::media::music_loop::{self, Pcm};
use crate::server::media::music_upload::decode;
use crate::server::media::notes_patch::{
    blank, instrument_list, parts_of, splice, Note, Part, Window,
};
use crate::server::media::notes_presets::Catalog;
use crate::server::media::notes_process::{self, Tempo, LICENSE, MAX_MIDI_BYTES, MODEL, PARTS};
use crate::server::media::notes_rate::{at_rate, parse_rate};
use crate::server::media::video_convert::Ffmpeg;
use crate::server::AppState;

type Form = Result<Multipart, MultipartRejection>;

/// `POST /v1/audio/midi`: a track in `audio`; optionally `part` and `format`.
pub async fn transcribe(State(state): State<AppState>, form: Form) -> Response {
    let Some((config, ffmpeg)) = set_up(&state.base_config.media) else {
        return not_configured();
    };
    let request = match read_transcription(form, &ffmpeg).await {
        Ok(request) => request,
        Err(message) => return invalid(&message),
    };
    tracing::info!(part = %request.part, "midi request");
    // On its own task, so that its folder is cleared away even if the client goes.
    let work = tokio::spawn(async move {
        let heard = notes_process::transcribe(&config, &request.track, &request.part).await?;
        anyhow::Ok((heard, request))
    });
    let (heard, request) = match work.await.map_err(anyhow::Error::from).and_then(|r| r) {
        Ok(done) => done,
        Err(e) => return failed(&e),
    };
    if request.as_midi {
        return file("audio/midi", "notes.mid", heard.midi);
    }
    Json(midi_body(
        &request.part,
        seconds_of(&request.track),
        &heard.notes,
        heard.tempo.as_ref(),
    ))
    .into_response()
}

/// The reply of `POST /v1/audio/midi` for the notes heard. `tempo` is an estimate of the beats
/// and bar lines, and `null` when the recording has no clear beat.
fn midi_body(part: &str, seconds: f64, notes: &[Note], tempo: Option<&Tempo>) -> serde_json::Value {
    json!({
        "object": "audio.midi",
        "model": MODEL,
        "license": LICENSE,
        "part": part,
        "duration_seconds": seconds,
        "notes": notes,
        "tempo": tempo,
    })
}

/// `GET /v1/audio/notes/instruments`: what `instrument` can be. `soundfont` limits the presets
/// to one SoundFont, and `group` and `kind` to one group or kind.
pub async fn instruments(
    State(state): State<AppState>,
    Query(filter): Query<HashMap<String, String>>,
) -> Response {
    let config = &state.base_config.media.music.notes;
    if !config.is_configured() {
        return not_configured();
    }
    let mut body = instrument_list();
    let mut soundfonts = serde_json::Map::new();
    for name in config.soundfont_names() {
        if filter
            .get("soundfont")
            .is_some_and(|only| only.trim() != name)
        {
            continue;
        }
        let Ok(path) = config.soundfont_named(Some(name)) else {
            continue;
        };
        let entry = match presets_of(path).await {
            Ok(presets) => json!({
                "presets": presets.listing(
                    filter.get("group").map(String::as_str),
                    filter.get("kind").map(String::as_str),
                ),
            }),
            Err(message) => json!({ "error": message }),
        };
        soundfonts.insert(name.to_string(), entry);
    }
    if soundfonts.is_empty() {
        return invalid(&format!(
            "`soundfont` must be one of: {}",
            config.soundfont_names().join(", ")
        ));
    }
    body["soundfonts"] = soundfonts.into();
    Json(body).into_response()
}

/// `POST /v1/audio/notes`: a track in `audio`, with `notes` and `instrument` (or `tracks`, to
/// play several instruments), `start` and `end`; optionally `format`. Without `audio`, `length` (seconds) says how long a silence to play
/// the notes over, and `start` and `end` default to the whole of it.
pub async fn replay(State(state): State<AppState>, form: Form) -> Response {
    let Some((config, ffmpeg)) = set_up(&state.base_config.media) else {
        return not_configured();
    };
    let request = match read_replay(form, &ffmpeg, &config).await {
        Ok(request) => request,
        Err(message) => return invalid(&message),
    };
    tracing::info!(
        tracks = request.parts.len(),
        notes = request
            .parts
            .iter()
            .map(|part| part.notes.len())
            .sum::<usize>(),
        "notes request"
    );
    let format = request.format;
    let work = tokio::spawn(patched(config, ffmpeg, request));
    match work.await.map_err(anyhow::Error::from).and_then(|r| r) {
        Ok(audio) => file(
            format.content_type(),
            &format!("edited.{}", format.name()),
            audio,
        ),
        Err(e) => failed(&e),
    }
}

async fn patched(config: NotesConfig, ffmpeg: Ffmpeg, request: Replay) -> Result<Bytes> {
    let Replay {
        track,
        parts,
        soundfont,
        rate,
        window,
        format,
    } = request;
    let played = notes_process::render(&config, &track, &soundfont, window, parts).await?;
    let spliced = tokio::task::spawn_blocking(move || splice(&track, &played, window)).await?;
    let edited = music_loop::write(&at_rate(&ffmpeg, spliced, rate).await?);
    match format {
        Format::Wav => Ok(edited.into()),
        Format::Ogg => ffmpeg.to_ogg_audio(edited.into()).await,
    }
}

struct Transcription {
    track: Pcm,
    part: String,
    as_midi: bool,
}

struct Replay {
    track: Pcm,
    parts: Vec<Part>,
    soundfont: PathBuf,
    rate: u32,
    window: Window,
    format: Format,
}

async fn read_transcription(form: Form, ffmpeg: &Ffmpeg) -> Result<Transcription, String> {
    let mut fields = Fields::read(form, &["audio", "part", "format"]).await?;
    let part = fields.text("part")?.unwrap_or_else(|| "melody".into());
    if !PARTS.contains(&part.as_str()) {
        return Err(format!("`part` must be one of: {}", PARTS.join(", ")));
    }
    let as_midi = match fields.text("format")?.as_deref() {
        None | Some("json") => false,
        Some("mid") => true,
        Some(_) => return Err("`format` must be json or mid".into()),
    };
    Ok(Transcription {
        track: fields.track(ffmpeg).await?,
        part,
        as_midi,
    })
}

/// Where the notes are played: over a recording, or over silence of a given length.
#[derive(Debug, PartialEq)]
enum Source {
    Recording,
    Silence(f64),
}

/// Which of `audio` and `length` a request has. Exactly one is wanted. The error is for the
/// client.
fn source_of(has_audio: bool, length: Option<&str>) -> Result<Source, String> {
    match (has_audio, length) {
        (true, None) => Ok(Source::Recording),
        (true, Some(_)) => Err(
            "`length` is for a request with no `audio`; with a recording the notes play over it"
                .into(),
        ),
        (false, None) => Err(
            "send the track as a file in `audio`, or `length` (seconds) to play the notes over \
             silence"
                .into(),
        ),
        (false, Some(text)) => text
            .trim()
            .parse()
            .map(Source::Silence)
            .map_err(|_| "`length` must be a number of seconds".into()),
    }
}

async fn read_replay(form: Form, ffmpeg: &Ffmpeg, config: &NotesConfig) -> Result<Replay, String> {
    let mut fields = Fields::read(
        form,
        &[
            "audio",
            "length",
            "notes",
            "instrument",
            "tracks",
            "midi",
            "soundfont",
            "sample_rate",
            "start",
            "end",
            "format",
        ],
    )
    .await?;
    let tracks = match fields.file("midi") {
        None => fields.text("tracks")?,
        Some(midi) => {
            if fields.has("notes") || fields.has("instrument") || fields.has("tracks") {
                return Err("send `midi` alone, without `notes`, `instrument` or `tracks`".into());
            }
            Some(midi_to_tracks(config, midi).await?)
        }
    };
    let soundfont = config
        .soundfont_named(fields.text("soundfont")?.as_deref())?
        .to_path_buf();
    let presets = presets_of(&soundfont).await?;
    let parts = parts_of(
        &presets,
        fields.text("notes")?.as_deref(),
        fields.text("instrument")?.as_deref(),
        tracks.as_deref(),
    )?;
    let rate = parse_rate(fields.text("sample_rate")?.as_deref())?;
    let format = match fields.text("format")?.as_deref() {
        None | Some("wav") => Format::Wav,
        Some("ogg") => Format::Ogg,
        Some(_) => return Err("`format` must be wav or ogg".into()),
    };
    let source = source_of(fields.has("audio"), fields.text("length")?.as_deref())?;
    let (track, window) = match source {
        Source::Recording => {
            let (start, end) = (fields.seconds("start")?, fields.seconds("end")?);
            let track = fields.track(ffmpeg).await?;
            let window = Window::new(start, end, seconds_of(&track))?;
            (track, window)
        }
        Source::Silence(length) => {
            let track = blank(length)?;
            let start = fields.optional_seconds("start")?.unwrap_or(0.0);
            let end = fields.optional_seconds("end")?.unwrap_or(length);
            let window = Window::new(start, end, length)?;
            (track, window)
        }
    };
    Ok(Replay {
        window,
        track,
        parts,
        soundfont,
        rate,
        format,
    })
}

/// The presets in the SoundFont at `path`. The error is for the client.
async fn presets_of(path: &std::path::Path) -> Result<Catalog, String> {
    let path = path.to_path_buf();
    let read = tokio::task::spawn_blocking(move || Catalog::read(&path)).await;
    read.map_err(|_| "the SoundFont could not be read".to_string())?
}

/// The tracks in an uploaded MIDI file, as the JSON `tracks` takes. The error is for the client.
async fn midi_to_tracks(config: &NotesConfig, midi: Bytes) -> Result<String, String> {
    if midi.len() > MAX_MIDI_BYTES {
        return Err(format!("`midi` may be at most {MAX_MIDI_BYTES} bytes"));
    }
    if !midi.starts_with(b"MThd") {
        return Err("`midi` is not a MIDI file".into());
    }
    notes_process::midi_tracks(config, midi).await.map_err(|e| {
        tracing::error!(error = %format!("{e:#}"), "reading a MIDI file failed");
        "`midi` could not be read as a MIDI file".to_string()
    })
}

/// The parts of a form, by name.
struct Fields(HashMap<String, Bytes>);

impl Fields {
    async fn read(form: Form, known: &[&str]) -> Result<Self, String> {
        Self::from_parts(read_parts(form).await?, known)
    }

    fn from_parts(parts: Vec<(String, Bytes)>, known: &[&str]) -> Result<Self, String> {
        let mut fields = HashMap::new();
        for (name, content) in parts {
            if !known.contains(&name.as_str()) {
                return Err(format!(
                    "unknown field `{name}`; the fields are: {}",
                    known.join(", ")
                ));
            }
            if fields.insert(name.clone(), content).is_some() {
                return Err(format!("`{name}` was sent twice"));
            }
        }
        Ok(Self(fields))
    }

    fn text(&mut self, name: &str) -> Result<Option<String>, String> {
        let Some(content) = self.0.remove(name) else {
            return Ok(None);
        };
        match String::from_utf8(content.to_vec()) {
            Ok(text) => Ok(Some(text)),
            Err(_) => Err(format!("`{name}` is not text")),
        }
    }

    fn required(&mut self, name: &str) -> Result<String, String> {
        self.text(name)?
            .ok_or_else(|| format!("`{name}` is required"))
    }

    fn seconds(&mut self, name: &str) -> Result<f64, String> {
        let text = self.required(name)?;
        text.trim()
            .parse()
            .map_err(|_| format!("`{name}` must be a number of seconds"))
    }

    fn optional_seconds(&mut self, name: &str) -> Result<Option<f64>, String> {
        match self.text(name)? {
            None => Ok(None),
            Some(text) => text
                .trim()
                .parse()
                .map(Some)
                .map_err(|_| format!("`{name}` must be a number of seconds")),
        }
    }

    /// An uploaded file, taken out of the form.
    fn file(&mut self, name: &str) -> Option<Bytes> {
        self.0.remove(name)
    }

    fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    async fn track(&mut self, ffmpeg: &Ffmpeg) -> Result<Pcm, String> {
        let file = self
            .0
            .remove("audio")
            .ok_or("send the track as a file, in `audio`")?;
        let track = decode(ffmpeg, file).await?;
        if seconds_of(&track) > MAX_SECONDS {
            return Err(format!("a track may be at most {MAX_SECONDS} seconds long"));
        }
        Ok(track)
    }
}

fn set_up(media: &MediaConfig) -> Option<(NotesConfig, Ffmpeg)> {
    let notes = &media.music.notes;
    notes
        .is_configured()
        .then(|| Some((notes.clone(), Ffmpeg::from_config(media)?)))
        .flatten()
}

fn seconds_of(track: &Pcm) -> f64 {
    (track.samples.len() / usize::from(track.channels)) as f64 / f64::from(track.rate)
}

fn not_configured() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "note-by-note editing is not configured on this server",
    )
}

fn invalid(message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, "invalid_request_error", message)
}

fn failed(e: &anyhow::Error) -> Response {
    tracing::error!(error = %format!("{e:#}"), "notes request failed");
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "api_error",
        &reason(e, "working with the notes"),
    )
}

fn file(content_type: &str, name: &str, content: Bytes) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        content,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(parts: &[(&str, &str)]) -> Result<Fields, String> {
        let parts = parts
            .iter()
            .map(|(name, value)| (name.to_string(), Bytes::from(value.to_string())))
            .collect();
        Fields::from_parts(parts, &["audio", "start"])
    }

    #[test]
    fn an_unknown_or_repeated_field_is_refused() {
        assert!(fields(&[("prompt", "x")]).is_err());
        assert!(fields(&[("start", "1"), ("start", "2")]).is_err());
    }

    #[test]
    fn seconds_have_to_be_a_number() {
        assert_eq!(
            fields(&[("start", "2.5")]).unwrap().seconds("start"),
            Ok(2.5)
        );
        assert!(fields(&[("start", "soon")])
            .unwrap()
            .seconds("start")
            .is_err());
        assert!(fields(&[]).unwrap().seconds("start").is_err());
    }

    #[test]
    fn optional_seconds_may_be_left_out_but_not_garbled() {
        assert_eq!(fields(&[]).unwrap().optional_seconds("start"), Ok(None));
        assert_eq!(
            fields(&[("start", "1.5")])
                .unwrap()
                .optional_seconds("start"),
            Ok(Some(1.5))
        );
        assert!(fields(&[("start", "x")])
            .unwrap()
            .optional_seconds("start")
            .is_err());
    }

    #[test]
    fn the_midi_reply_carries_the_tempo_or_null() {
        let notes = vec![Note {
            start: 0.5,
            end: 1.0,
            pitch: 40,
            velocity: 71,
            bends: vec![],
        }];
        let tempo = Tempo {
            bpm: 120.0,
            beats_per_bar: 4,
            beats: vec![0.5, 1.0],
            downbeats: vec![0.5],
            estimated: true,
        };

        let with = midi_body("bass", 12.5, &notes, Some(&tempo));
        assert_eq!(with["tempo"]["bpm"], 120.0);
        assert_eq!(with["tempo"]["downbeats"], json!([0.5]));
        assert_eq!(with["tempo"]["estimated"], true);
        assert_eq!(with["notes"][0]["pitch"], 40);
        assert_eq!(with["part"], "bass");
        assert_eq!(with["duration_seconds"], 12.5);

        let without = midi_body("bass", 12.5, &notes, None);
        assert_eq!(without["tempo"], serde_json::Value::Null);
    }

    #[test]
    fn the_instrument_list_names_every_program_group_and_kit() {
        let list = instrument_list();
        let all = list["instruments"].as_array().unwrap();
        assert_eq!(all.len(), 128);
        assert_eq!(all[0]["name"], "Acoustic Grand Piano");
        assert_eq!(all[0]["alias"], "piano");
        assert_eq!(all[0]["group"], "Piano");
        assert_eq!(all[32]["alias"], "bass");
        assert_eq!(all[127]["name"], "Gunshot");
        assert_eq!(all[127]["group"], "Sound Effects");
        assert_eq!(all[2]["alias"], serde_json::Value::Null);
        assert_eq!(list["drum_kits"][0], json!({"name": "drums", "kit": 0}));
        assert_eq!(list["drum_kits"].as_array().unwrap().len(), 7);
        assert_eq!(list["drum_pitches"], json!({"from": 27, "to": 87}));
    }

    #[test]
    fn a_request_needs_a_recording_or_a_length_and_not_both() {
        assert_eq!(source_of(true, None), Ok(Source::Recording));
        assert_eq!(source_of(false, Some(" 8.5 ")), Ok(Source::Silence(8.5)));

        let neither = source_of(false, None).unwrap_err();
        assert!(
            neither.contains("`audio`") && neither.contains("`length`"),
            "{neither}"
        );
        assert!(source_of(true, Some("8")).unwrap_err().contains("`length`"));
        assert!(source_of(false, Some("long")).is_err());
    }
}
