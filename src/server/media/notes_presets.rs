//! What a SoundFont holds: its presets (a bank and a program, with a name), read from the file's
//! preset list. A request may name any of them, so every one of them can be heard.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::{json, Value};

use super::notes_voices::{group_of, Voice, DRUM_BANK};

/// The bank where a SoundFont may keep drum kits that play on a melodic channel.
const KIT_BANK: u16 = 120;

/// Bytes of one preset record in the file (`sfPresetHeader`).
const RECORD: usize = 38;

/// The most bytes of preset lists read: a few hundred records are about 10 KB, so more than this
/// is not a SoundFont.
const MAX_PRESET_LIST: u64 = 4 << 20;

/// One preset: a program on a bank. Bank 128 holds the drum kits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Preset {
    pub bank: u16,
    pub program: u8,
    pub name: String,
}

impl Preset {
    /// What plays this preset.
    pub(crate) fn voice(&self) -> Voice {
        Voice {
            bank: self.bank,
            program: self.program,
        }
    }

    /// The preset as a picker lists it. `id` is what `instrument` accepts for it.
    fn listing(&self) -> Value {
        // Bank 120 holds drum kits played like instruments (GeneralUser GS has 13).
        let kit = matches!(self.bank, DRUM_BANK | KIT_BANK);
        let kind = match self.bank {
            _ if kit => "drum_kit",
            0 => "base",
            _ => "variation",
        };
        let group = (!kit).then(|| group_of(self.program));
        json!({
            "id": format!("{}:{}", self.bank, self.program),
            "bank": self.bank,
            "program": self.program,
            "name": self.name,
            "group": group,
            "kind": kind,
        })
    }
}

/// The presets of one SoundFont, lowest bank and program first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Catalog {
    presets: Vec<Preset>,
}

impl Catalog {
    /// A catalog of `presets`.
    pub(crate) fn new(mut presets: Vec<Preset>) -> Self {
        presets.sort_by_key(|preset| (preset.bank, preset.program));
        Self { presets }
    }

    /// The presets in the SoundFont file at `path`. The error is for the client.
    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|_| "the SoundFont could not be opened")?;
        Self::parse(&mut file)
    }

    /// The presets in a SoundFont 2 file. Only its preset list is read, not the samples.
    pub(crate) fn parse<R: Read + Seek>(file: &mut R) -> Result<Self, String> {
        let unreadable = |_| "the SoundFont could not be read".to_string();
        let mut head = [0u8; 12];
        file.read_exact(&mut head).map_err(unreadable)?;
        if &head[0..4] != b"RIFF" || &head[8..12] != b"sfbk" {
            return Err("the SoundFont is not a SoundFont 2 file".into());
        }
        loop {
            let mut chunk = [0u8; 8];
            if file.read_exact(&mut chunk).is_err() {
                return Err("the SoundFont has no preset list".into());
            }
            let size = u64::from(u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]));
            let padded = size + (size & 1);
            if &chunk[0..4] != b"LIST" {
                skip(file, padded)?;
                continue;
            }
            let mut kind = [0u8; 4];
            file.read_exact(&mut kind).map_err(unreadable)?;
            let body = padded
                .checked_sub(4)
                .ok_or("the SoundFont is damaged".to_string())?;
            if &kind != b"pdta" {
                skip(file, body)?;
                continue;
            }
            if body > MAX_PRESET_LIST {
                return Err("the SoundFont's preset list is too large".into());
            }
            let mut lists = Vec::new();
            file.take(body)
                .read_to_end(&mut lists)
                .map_err(unreadable)?;
            return presets_in(&lists).map(Self::new);
        }
    }

    /// Whether the SoundFont holds this bank and program.
    pub(crate) fn has(&self, bank: u16, program: u8) -> bool {
        self.presets
            .iter()
            .any(|preset| preset.bank == bank && preset.program == program)
    }

    /// The preset called `name`, in any case; the lowest bank when several have the name.
    pub(crate) fn named(&self, name: &str) -> Option<&Preset> {
        let name = name.trim();
        self.presets
            .iter()
            .find(|preset| preset.name.eq_ignore_ascii_case(name))
    }

    /// Every preset, for a picker, with `group` or `kind` as the only ones when given.
    pub(crate) fn listing(&self, group: Option<&str>, kind: Option<&str>) -> Vec<Value> {
        self.presets
            .iter()
            .map(Preset::listing)
            .filter(|entry| matches(entry, "group", group) && matches(entry, "kind", kind))
            .collect()
    }
}

/// Whether `entry[key]` is `wanted` (in any case), or nothing is wanted.
fn matches(entry: &Value, key: &str, wanted: Option<&str>) -> bool {
    wanted.is_none_or(|wanted| {
        entry[key]
            .as_str()
            .is_some_and(|value| value.eq_ignore_ascii_case(wanted.trim()))
    })
}

fn skip<R: Seek>(file: &mut R, bytes: u64) -> Result<(), String> {
    let bytes = i64::try_from(bytes).map_err(|_| "the SoundFont is damaged".to_string())?;
    file.seek(SeekFrom::Current(bytes))
        .map(drop)
        .map_err(|_| "the SoundFont could not be read".to_string())
}

/// The presets in the body of the `pdta` list: its `phdr` chunk, less the closing record.
fn presets_in(lists: &[u8]) -> Result<Vec<Preset>, String> {
    let mut rest = lists;
    while rest.len() >= 8 {
        let size = u32::from_le_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
        let body = rest.get(8..8 + size).ok_or("the SoundFont is damaged")?;
        if &rest[0..4] == b"phdr" {
            let records = body.chunks_exact(RECORD).count().saturating_sub(1);
            return Ok(body
                .chunks_exact(RECORD)
                .take(records)
                .filter_map(record)
                .collect());
        }
        rest = rest.get(8 + size + (size & 1)..).unwrap_or_default();
    }
    Err("the SoundFont has no preset list".into())
}

/// A preset from its record: a name of 20 bytes, then the program and the bank. Presets outside
/// the General MIDI ranges cannot be played, so they are left out.
fn record(bytes: &[u8]) -> Option<Preset> {
    let name = String::from_utf8_lossy(&bytes[0..20]);
    let name = name.split('\0').next().unwrap_or_default().trim();
    let program = u16::from_le_bytes([bytes[20], bytes[21]]);
    let bank = u16::from_le_bytes([bytes[22], bytes[23]]);
    Some(Preset {
        bank: (bank <= DRUM_BANK).then_some(bank)?,
        program: u8::try_from(program)
            .ok()
            .filter(|program| *program < 128)?,
        name: name.to_string(),
    })
}
