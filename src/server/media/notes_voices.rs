//! What can play notes: the General MIDI instruments and drum kits, and the names a request may
//! use for them.

use super::notes_patch::Note;
use super::notes_presets::{Catalog, Preset};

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

/// The group of the General MIDI program `program`.
pub(crate) fn group_of(program: u8) -> &'static str {
    GROUPS[usize::from(program) / 8]
}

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
                "`instrument` must be a General MIDI program from 0 to 127, a `bank:program` such \
                 as 8:25, a preset name from GET /v1/audio/notes/instruments, or one of: {}",
                names.join(", ")
            ))
        }
    }
}

/// The voice for `instrument` in the SoundFont whose presets are `presets`: anything
/// `voice_for` takes, a `bank:program` (such as `8:25`, or `128:25` for a drum kit), or the name
/// of a preset (in any case). The error is for the client.
pub(crate) fn voice_in(instrument: &str, presets: &Catalog) -> Result<Voice, String> {
    let text = instrument.trim();
    let voice = match text.split_once(':') {
        Some((bank, program)) => bank_and_program(bank, program)?,
        None => match voice_for(text) {
            Ok(voice) => voice,
            Err(not_a_name) => presets.named(text).map(Preset::voice).ok_or(not_a_name)?,
        },
    };
    if presets.has(voice.bank, voice.program) {
        Ok(voice)
    } else {
        Err(format!(
            "the SoundFont has no preset {}:{}; GET /v1/audio/notes/instruments lists what it has",
            voice.bank, voice.program
        ))
    }
}

/// The voice of `bank:program`. The error is for the client.
fn bank_and_program(bank: &str, program: &str) -> Result<Voice, String> {
    let bank = bank.trim().parse::<u16>().ok().filter(|b| *b <= DRUM_BANK);
    let program = program.trim().parse::<u8>().ok().filter(|p| *p < 128);
    match (bank, program) {
        (Some(bank), Some(program)) => Ok(Voice { bank, program }),
        _ => Err(
            "`instrument` as `bank:program` needs a bank from 0 to 128 (128 holds the drum kits) \
             and a program from 0 to 127"
                .into(),
        ),
    }
}

/// The General MIDI programs and drum kits, as a SoundFont that holds just those.
#[cfg(test)]
pub(crate) fn general_midi() -> Catalog {
    let programs = (0..128u8).map(|program| (0, program));
    let kits = DRUM_KITS.iter().map(|(_, kit)| (DRUM_BANK, *kit));
    Catalog::new(
        programs
            .chain(kits)
            .map(|(bank, program)| Preset {
                bank,
                program,
                name: format!("{bank}:{program}"),
            })
            .collect(),
    )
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
