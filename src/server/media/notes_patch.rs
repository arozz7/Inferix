//! Puts re-played notes into a recording: what a request for that must look like, and the
//! splice itself. Outside the edited seconds, and the fades around them, the recording is
//! left exactly as it was.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::music_clip::MAX_SECONDS;
use super::music_loop::Pcm;

/// Most notes in one request.
pub(crate) const MAX_NOTES: usize = 20_000;
/// The shortest stretch that can be replaced, in seconds.
const MIN_WINDOW: f64 = 0.1;
/// The sample rate of a recording made up of silence.
const BLANK_RATE: u32 = 48_000;

/// The recording starts giving way this long before the edited seconds.
const FADE_IN_FROM: f64 = 0.15;
/// The notes have taken over this long before the edited seconds.
const FADE_IN_TO: f64 = 0.03;
/// The notes start giving way again this long after, which leaves room for them to ring.
const FADE_OUT_FROM: f64 = 0.13;
/// The recording is back untouched this long after the edited seconds.
const FADE_OUT_TO: f64 = 0.25;

/// How far either side of the edit the recording is listened to, to set the notes' level.
const LEVEL_REACH: f64 = 4.0;
/// The length of the blocks that levels are measured in, in seconds.
const BLOCK: f64 = 0.05;
/// A block quieter than this (about -50 dB) is a rest, and says nothing about the level.
const SILENT: f64 = 100.0;
/// The notes are turned up or down by this factor at most (12 dB).
const MAX_GAIN: f64 = 4.0;

/// Most bend values for one note.
pub(crate) const MAX_BENDS: usize = 2_000;
/// The furthest a note can be bent, up or down, in semitones.
pub(crate) const MAX_BEND: f64 = 12.0;

/// One note: when it sounds, in seconds, and its MIDI pitch and velocity. `bends` is the pitch
/// in semitones above or below the note, at evenly spaced moments from its start to its end.
/// It is left out when the note does not bend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Note {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    #[serde(default = "default_velocity")]
    pub velocity: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<f64>,
}

fn default_velocity() -> u8 {
    100
}

use super::notes_presets::Catalog;
pub(crate) use super::notes_voices::{check_drum_pitches, instrument_list, voice_in, Voice};

/// Silence `length` seconds long, to play notes over when there is no recording.
pub(crate) fn blank(length: f64) -> Result<Pcm, String> {
    if !(MIN_WINDOW..=MAX_SECONDS).contains(&length) {
        return Err(format!(
            "`length` must be from {MIN_WINDOW} to {MAX_SECONDS} seconds"
        ));
    }
    let frames = (length * f64::from(BLANK_RATE)).round() as usize;
    Ok(Pcm {
        rate: BLANK_RATE,
        channels: 2,
        samples: vec![0; frames * 2],
    })
}

/// The notes in `json`, checked. The error is for the client.
pub(crate) fn parse_notes(json: &[u8]) -> Result<Vec<Note>, String> {
    let notes: Vec<Note> = serde_json::from_slice(json)
        .map_err(|e| format!("`notes` must be a JSON list of {{start, end, pitch}}: {e}"))?;
    check_notes(&notes)?;
    Ok(notes)
}

/// Whether `notes` can be played. The error is for the client.
fn check_notes(notes: &[Note]) -> Result<(), String> {
    if notes.len() > MAX_NOTES {
        return Err(format!("`notes` may hold at most {MAX_NOTES} notes"));
    }
    for (index, note) in notes.iter().enumerate() {
        let timed = note.start >= 0.0 && note.end > note.start && note.end.is_finite();
        if !timed {
            return Err(format!(
                "note {index}: `start` must be 0 or more and `end` after it, in seconds"
            ));
        }
        if note.pitch > 127 || !(1..=127).contains(&note.velocity) {
            return Err(format!(
                "note {index}: `pitch` must be from 0 to 127 and `velocity` from 1 to 127"
            ));
        }
        let bent = note.bends.len() <= MAX_BENDS && note.bends.iter().all(|b| b.abs() <= MAX_BEND);
        if !bent {
            return Err(format!(
                "note {index}: `bends` must be at most {MAX_BENDS} numbers, each from -{MAX_BEND} \
                 to {MAX_BEND} (semitones)"
            ));
        }
    }
    Ok(())
}

/// Most instruments played together in one request.
pub(crate) const MAX_TRACKS: usize = 16;

/// The notes one instrument plays.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Part {
    pub voice: Voice,
    pub notes: Vec<Note>,
}

/// One entry of the `tracks` list, as it is sent.
#[derive(Deserialize)]
struct TrackRequest {
    instrument: String,
    notes: Vec<Note>,
}

/// The instruments of a request and the notes each plays. Either `notes` with `instrument`
/// (one instrument) or `tracks` (a JSON list of `{instrument, notes}`) is wanted, not both.
/// The error is for the client. `presets` are the ones in the SoundFont that will play them.
pub(crate) fn parts_of(
    presets: &Catalog,
    notes: Option<&str>,
    instrument: Option<&str>,
    tracks: Option<&str>,
) -> Result<Vec<Part>, String> {
    let parts = match (notes, instrument, tracks) {
        (Some(notes), Some(instrument), None) => vec![Part {
            voice: voice_in(instrument, presets)?,
            notes: parse_notes(notes.as_bytes())?,
        }],
        (None, None, Some(tracks)) => parse_tracks(tracks.as_bytes(), presets)?,
        (_, _, Some(_)) => {
            return Err("send `tracks`, or `notes` with `instrument`, and not both".into())
        }
        (None, _, None) => {
            return Err(
                "`notes` is required (with `instrument`), or send `tracks`: a list of \
                 {instrument, notes}"
                    .into(),
            )
        }
        (Some(_), None, None) => return Err("`instrument` is required".into()),
    };
    let count = parts.len();
    let mut parts = parts;
    for (index, part) in parts.iter_mut().enumerate() {
        if part.voice.is_drums() {
            check_drum_pitches(&part.notes).map_err(|e| label(index, count, e))?;
            // A drum is struck, not bent.
            part.notes.iter_mut().for_each(|note| note.bends.clear());
        }
    }
    Ok(parts)
}

fn parse_tracks(json: &[u8], presets: &Catalog) -> Result<Vec<Part>, String> {
    let tracks: Vec<TrackRequest> = serde_json::from_slice(json)
        .map_err(|e| format!("`tracks` must be a JSON list of {{instrument, notes}}: {e}"))?;
    if tracks.is_empty() || tracks.len() > MAX_TRACKS {
        return Err(format!("`tracks` must hold from 1 to {MAX_TRACKS} tracks"));
    }
    let total: usize = tracks.iter().map(|t| t.notes.len()).sum();
    if total > MAX_NOTES {
        return Err(format!(
            "`tracks` may hold at most {MAX_NOTES} notes in all"
        ));
    }
    let count = tracks.len();
    tracks
        .into_iter()
        .enumerate()
        .map(|(index, track)| {
            let voice = voice_in(&track.instrument, presets).map_err(|e| label(index, count, e))?;
            check_notes(&track.notes).map_err(|e| label(index, count, e))?;
            Ok(Part {
                voice,
                notes: track.notes,
            })
        })
        .collect()
}

/// `message` with the track it is about, when there are several.
fn label(index: usize, count: usize, message: String) -> String {
    if count > 1 {
        format!("track {index}: {message}")
    } else {
        message
    }
}

/// The seconds of a recording that are to be replaced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Window {
    start: f64,
    end: f64,
}

impl Window {
    /// The stretch from `start` to `end` of a recording `length` seconds long. The error is
    /// for the client.
    pub(crate) fn new(start: f64, end: f64, length: f64) -> Result<Self, String> {
        let inside = start >= 0.0 && end <= length && end - start >= MIN_WINDOW;
        if !inside {
            return Err(format!(
                "`start` and `end` must lie inside the recording, which is {length:.1} seconds \
                 long, at least {MIN_WINDOW} seconds apart"
            ));
        }
        Ok(Self { start, end })
    }

    /// Those of `notes` that can be heard in the window or its fades. One that began
    /// earlier and is still sounding is among them.
    pub(crate) fn audible(&self, notes: Vec<Note>) -> Vec<Note> {
        let (from, to) = (self.start - FADE_IN_FROM, self.end + FADE_OUT_TO);
        notes
            .into_iter()
            .filter(|note| note.end > from && note.start < to)
            .collect()
    }

    /// How much of the result at `time` is the played notes, from 0 to 1.
    fn weight(&self, time: f64) -> f64 {
        let rising = (time - (self.start - FADE_IN_FROM)) / (FADE_IN_FROM - FADE_IN_TO);
        let falling = ((self.end + FADE_OUT_TO) - time) / (FADE_OUT_TO - FADE_OUT_FROM);
        rising.min(falling).clamp(0.0, 1.0)
    }
}

/// `recording` with `played` in place of it during `window`. `played` is the notes, rendered
/// at the recording's rate and length.
pub(crate) fn splice(recording: &Pcm, played: &Pcm, window: Window) -> Pcm {
    let channels = usize::from(recording.channels);
    let rate = f64::from(recording.rate);
    let frames = recording.samples.len() / channels;
    let frame_at = |seconds: f64| ((seconds * rate).max(0.0) as usize).min(frames);
    let gain = gain_for(recording, played, window);

    let mut samples = recording.samples.clone();
    let touched = frame_at(window.start - FADE_IN_FROM)..frame_at(window.end + FADE_OUT_TO + BLOCK);
    for frame in touched {
        let weight = window.weight(frame as f64 / rate);
        if weight == 0.0 {
            continue;
        }
        let first = frame * channels;
        let this_frame = &mut samples[first..first + channels];
        for (index, sample) in (first..).zip(this_frame) {
            let note = f64::from(played.samples.get(index).copied().unwrap_or(0)) * gain;
            let mixed = f64::from(*sample) * (1.0 - weight) + note * weight;
            *sample = mixed
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        }
    }
    Pcm {
        rate: recording.rate,
        channels: recording.channels,
        samples,
    }
}

/// How much to turn `played` up or down so that it sits where the recording does.
///
/// Measured around the edit and not only inside it: the edit may put notes where there was
/// a rest, or take every note away.
fn gain_for(recording: &Pcm, played: &Pcm, window: Window) -> f64 {
    let per_second = f64::from(recording.rate) * f64::from(recording.channels);
    let at = |seconds: f64| (seconds.max(0.0) * per_second) as usize;
    let around = at(window.start - LEVEL_REACH)..at(window.end + LEVEL_REACH);
    let there = loudness(recording, around).or_else(|| loudness(recording, 0..usize::MAX));
    match (there, loudness(played, 0..usize::MAX)) {
        (Some(there), Some(notes)) => (there / notes).clamp(1.0 / MAX_GAIN, MAX_GAIN),
        _ => 1.0,
    }
}

/// The RMS of the blocks in `range` of `audio` that are not rests. `None` if all are.
fn loudness(audio: &Pcm, range: Range<usize>) -> Option<f64> {
    let end = range.end.min(audio.samples.len());
    let samples = audio.samples.get(range.start.min(end)..end)?;
    let block = ((f64::from(audio.rate) * BLOCK) as usize).max(1) * usize::from(audio.channels);
    let (mut energy, mut counted) = (0.0, 0usize);
    for chunk in samples.chunks(block) {
        let sum: f64 = chunk.iter().map(|&s| f64::from(s).powi(2)).sum();
        if (sum / chunk.len() as f64).sqrt() > SILENT {
            energy += sum;
            counted += chunk.len();
        }
    }
    (counted > 0).then(|| (energy / counted as f64).sqrt())
}
