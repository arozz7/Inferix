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

/// One note: when it sounds, in seconds, and its MIDI pitch and velocity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Note {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    #[serde(default = "default_velocity")]
    pub velocity: u8,
}

fn default_velocity() -> u8 {
    100
}

/// The instruments that have a name, with their General MIDI program numbers.
const INSTRUMENTS: [(&str, u8); 20] = [
    ("piano", 0),
    ("electric-piano", 4),
    ("harpsichord", 6),
    ("glockenspiel", 9),
    ("music-box", 10),
    ("vibraphone", 11),
    ("marimba", 12),
    ("bells", 14),
    ("organ", 19),
    ("guitar", 24),
    ("electric-guitar", 27),
    ("bass", 32),
    ("electric-bass", 33),
    ("violin", 40),
    ("cello", 42),
    ("strings", 48),
    ("trumpet", 56),
    ("sax", 65),
    ("flute", 73),
    ("synth", 80),
];

/// The General MIDI instruments, by program number, in groups of eight.
const GENERAL_MIDI: [&str; 128] = [
    "Acoustic Grand Piano",
    "Bright Acoustic Piano",
    "Electric Grand Piano",
    "Honky-tonk Piano",
    "Electric Piano 1",
    "Electric Piano 2",
    "Harpsichord",
    "Clavinet",
    "Celesta",
    "Glockenspiel",
    "Music Box",
    "Vibraphone",
    "Marimba",
    "Xylophone",
    "Tubular Bells",
    "Dulcimer",
    "Drawbar Organ",
    "Percussive Organ",
    "Rock Organ",
    "Church Organ",
    "Reed Organ",
    "Accordion",
    "Harmonica",
    "Tango Accordion",
    "Nylon Guitar",
    "Steel Guitar",
    "Jazz Guitar",
    "Clean Electric Guitar",
    "Muted Electric Guitar",
    "Overdriven Guitar",
    "Distortion Guitar",
    "Guitar Harmonics",
    "Acoustic Bass",
    "Fingered Bass",
    "Picked Bass",
    "Fretless Bass",
    "Slap Bass 1",
    "Slap Bass 2",
    "Synth Bass 1",
    "Synth Bass 2",
    "Violin",
    "Viola",
    "Cello",
    "Contrabass",
    "Tremolo Strings",
    "Pizzicato Strings",
    "Orchestral Harp",
    "Timpani",
    "String Ensemble 1",
    "String Ensemble 2",
    "Synth Strings 1",
    "Synth Strings 2",
    "Choir Aahs",
    "Voice Oohs",
    "Synth Voice",
    "Orchestra Hit",
    "Trumpet",
    "Trombone",
    "Tuba",
    "Muted Trumpet",
    "French Horn",
    "Brass Section",
    "Synth Brass 1",
    "Synth Brass 2",
    "Soprano Sax",
    "Alto Sax",
    "Tenor Sax",
    "Baritone Sax",
    "Oboe",
    "English Horn",
    "Bassoon",
    "Clarinet",
    "Piccolo",
    "Flute",
    "Recorder",
    "Pan Flute",
    "Blown Bottle",
    "Shakuhachi",
    "Whistle",
    "Ocarina",
    "Square Lead",
    "Sawtooth Lead",
    "Calliope Lead",
    "Chiff Lead",
    "Charang Lead",
    "Voice Lead",
    "Fifths Lead",
    "Bass and Lead",
    "New Age Pad",
    "Warm Pad",
    "Polysynth Pad",
    "Choir Pad",
    "Bowed Pad",
    "Metallic Pad",
    "Halo Pad",
    "Sweep Pad",
    "Rain FX",
    "Soundtrack FX",
    "Crystal FX",
    "Atmosphere FX",
    "Brightness FX",
    "Goblins FX",
    "Echoes FX",
    "Sci-fi FX",
    "Sitar",
    "Banjo",
    "Shamisen",
    "Koto",
    "Kalimba",
    "Bagpipe",
    "Fiddle",
    "Shanai",
    "Tinkle Bell",
    "Agogo",
    "Steel Drums",
    "Woodblock",
    "Taiko Drum",
    "Melodic Tom",
    "Synth Drum",
    "Reverse Cymbal",
    "Guitar Fret Noise",
    "Breath Noise",
    "Seashore",
    "Bird Tweet",
    "Telephone Ring",
    "Helicopter",
    "Applause",
    "Gunshot",
];

/// The names of the 16 groups of eight General MIDI instruments.
const GROUPS: [&str; 16] = [
    "Piano",
    "Chromatic Percussion",
    "Organ",
    "Guitar",
    "Bass",
    "Strings",
    "Ensemble",
    "Brass",
    "Reed",
    "Pipe",
    "Synth Lead",
    "Synth Pad",
    "Synth Effects",
    "Ethnic",
    "Percussive",
    "Sound Effects",
];

/// The bank of a SoundFont that holds the General MIDI drum kits.
pub(crate) const DRUM_BANK: u16 = 128;

/// The drum kits that have a name, with their General MIDI kit (program) numbers.
const DRUM_KITS: [(&str, u8); 7] = [
    ("drums", 0),
    ("drums-room", 8),
    ("drums-power", 16),
    ("drums-electronic", 24),
    ("drums-jazz", 32),
    ("drums-brush", 40),
    ("drums-orchestra", 48),
];

/// The lowest and highest pitch that is a drum in the General MIDI drum map.
const DRUM_PITCHES: std::ops::RangeInclusive<u8> = 27..=87;

/// What plays the notes: a program on a bank of the SoundFont. Bank 128 holds the drum kits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Voice {
    pub bank: u16,
    pub program: u8,
}

impl Voice {
    /// Whether this is a drum kit, whose pitches name drums and not notes.
    pub(crate) fn is_drums(&self) -> bool {
        self.bank == DRUM_BANK
    }
}

/// The voice for `instrument`: a drum kit name, an instrument name, or a General MIDI program
/// number. The error is for the client.
pub(crate) fn voice_for(instrument: &str) -> Result<Voice, String> {
    if let Some((_, kit)) = DRUM_KITS.iter().find(|(name, _)| *name == instrument) {
        return Ok(Voice {
            bank: DRUM_BANK,
            program: *kit,
        });
    }
    if let Some((_, program)) = INSTRUMENTS.iter().find(|(name, _)| *name == instrument) {
        return Ok(Voice {
            bank: 0,
            program: *program,
        });
    }
    match instrument.parse::<u8>() {
        Ok(program) if program < 128 => Ok(Voice { bank: 0, program }),
        _ => {
            let names: Vec<_> = INSTRUMENTS
                .iter()
                .map(|(name, _)| *name)
                .chain(DRUM_KITS.iter().map(|(name, _)| *name))
                .collect();
            Err(format!(
                "`instrument` must be a General MIDI program from 0 to 127, or one of: {}",
                names.join(", ")
            ))
        }
    }
}

/// Everything `instrument` can be, for a picker: every General MIDI program (with its group
/// and the short name that can be sent in its place, when it has one), and the drum kits.
pub(crate) fn instrument_list() -> serde_json::Value {
    let programs: Vec<_> = GENERAL_MIDI
        .iter()
        .enumerate()
        .map(|(program, name)| {
            let alias = INSTRUMENTS.iter().find(|(_, p)| usize::from(*p) == program);
            serde_json::json!({
                "program": program,
                "name": name,
                "group": GROUPS[program / 8],
                "alias": alias.map(|(alias, _)| alias),
            })
        })
        .collect();
    let drums: Vec<_> = DRUM_KITS
        .iter()
        .map(|(name, kit)| serde_json::json!({"name": name, "kit": kit}))
        .collect();
    serde_json::json!({
        "object": "audio.instruments",
        "instruments": programs,
        "drum_kits": drums,
        "drum_pitches": {"from": DRUM_PITCHES.start(), "to": DRUM_PITCHES.end()},
    })
}

/// Drum notes name a drum by pitch (36 is the bass drum, 38 the snare): outside the General
/// MIDI drum map there is nothing to play. The error is for the client.
pub(crate) fn check_drum_pitches(notes: &[Note]) -> Result<(), String> {
    match notes
        .iter()
        .position(|note| !DRUM_PITCHES.contains(&note.pitch))
    {
        None => Ok(()),
        Some(index) => Err(format!(
            "note {index}: a drum `pitch` must be from {} to {} (36 is the bass drum, 38 the snare)",
            DRUM_PITCHES.start(),
            DRUM_PITCHES.end()
        )),
    }
}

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
/// The error is for the client.
pub(crate) fn parts_of(
    notes: Option<&str>,
    instrument: Option<&str>,
    tracks: Option<&str>,
) -> Result<Vec<Part>, String> {
    let parts = match (notes, instrument, tracks) {
        (Some(notes), Some(instrument), None) => vec![Part {
            voice: voice_for(instrument)?,
            notes: parse_notes(notes.as_bytes())?,
        }],
        (None, None, Some(tracks)) => parse_tracks(tracks.as_bytes())?,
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
    for (index, part) in parts.iter().enumerate() {
        if part.voice.is_drums() {
            check_drum_pitches(&part.notes).map_err(|e| label(index, parts.len(), e))?;
        }
    }
    Ok(parts)
}

fn parse_tracks(json: &[u8]) -> Result<Vec<Part>, String> {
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
            let voice = voice_for(&track.instrument).map_err(|e| label(index, count, e))?;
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
