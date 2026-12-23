//! Reading a SoundFont's presets, and choosing one by `bank:program` or by name.

use std::io::Cursor;

use super::notes_presets::{Catalog, Preset};
use super::notes_voices::{general_midi, voice_in, Voice};

/// One `phdr` record: a name, a program and a bank.
fn record(name: &str, program: u16, bank: u16) -> Vec<u8> {
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(20, 0);
    bytes.extend(program.to_le_bytes());
    bytes.extend(bank.to_le_bytes());
    bytes.resize(38, 0);
    bytes
}

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = id.to_vec();
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(body);
    if body.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut inner = kind.to_vec();
    inner.extend(body);
    chunk(b"LIST", &inner)
}

/// A SoundFont file with samples in front of the preset list, as a real one has.
fn soundfont(records: &[(&str, u16, u16)]) -> Vec<u8> {
    let mut phdr: Vec<u8> = records
        .iter()
        .flat_map(|(name, program, bank)| record(name, *program, *bank))
        .collect();
    phdr.extend(record("EOP", 0, 0));
    let mut body = b"sfbk".to_vec();
    body.extend(list(b"INFO", &chunk(b"ifil", &[2, 0, 1, 0])));
    body.extend(list(b"sdta", &chunk(b"smpl", &[7; 4001])));
    body.extend(list(
        b"pdta",
        &[chunk(b"phdr", &phdr), chunk(b"pbag", &[0; 4])].concat(),
    ));
    chunk(b"RIFF", &body)
}

fn read(records: &[(&str, u16, u16)]) -> Result<Catalog, String> {
    Catalog::parse(&mut Cursor::new(soundfont(records)))
}

const FONT: [(&str, u16, u16); 6] = [
    ("Slap Bass 2", 37, 0),
    ("Acoustic Grand", 0, 0),
    ("Acid Bass", 38, 8),
    ("808/909", 25, 128),
    ("Standard 1", 0, 128),
    ("Jazz Kit", 32, 120),
];

#[test]
fn the_presets_are_read_without_the_closing_record() {
    let catalog = read(&FONT).unwrap();
    assert!(catalog.has(0, 37) && catalog.has(8, 38) && catalog.has(128, 25));
    assert!(!catalog.has(8, 37) && !catalog.has(0, 25));
    assert!(catalog.named("EOP").is_none());
    assert_eq!(catalog.listing(None, None).len(), 6);
}

#[test]
fn presets_that_cannot_be_played_are_left_out() {
    let catalog = read(&[
        ("Fine", 5, 0),
        ("High program", 200, 0),
        ("High bank", 1, 300),
    ])
    .unwrap();
    assert_eq!(catalog.listing(None, None).len(), 1);
}

#[test]
fn the_listing_says_what_each_preset_is() {
    let catalog = read(&FONT).unwrap();
    let all = catalog.listing(None, None);
    assert_eq!(all[0]["id"], "0:0");
    assert_eq!(all[0]["kind"], "base");
    assert_eq!(all[0]["group"], "Piano");
    let acid = catalog.listing(Some("bass"), Some("variation"));
    assert_eq!(acid.len(), 1);
    assert_eq!(acid[0]["name"], "Acid Bass");
    assert_eq!(acid[0]["id"], "8:38");
    let kits = catalog.listing(None, Some("drum_kit"));
    assert_eq!(kits.len(), 3);
    assert_eq!(kits[0]["group"], serde_json::Value::Null);
    assert_eq!(kits[0]["name"], "Jazz Kit");
    assert_eq!(catalog.listing(Some("Bass"), Some("variation")).len(), 1);
}

#[test]
fn a_file_that_is_not_a_soundfont_is_refused() {
    let mut wav = Cursor::new(b"RIFF\x04\0\0\0WAVE".to_vec());
    assert!(Catalog::parse(&mut wav)
        .unwrap_err()
        .contains("not a SoundFont"));
    assert!(Catalog::parse(&mut Cursor::new(Vec::new())).is_err());
    let mut cut = soundfont(&FONT);
    cut.truncate(60);
    assert!(Catalog::parse(&mut Cursor::new(cut)).is_err());
    let no_list = chunk(b"RIFF", &[b"sfbk".to_vec(), list(b"INFO", &[])].concat());
    assert!(Catalog::parse(&mut Cursor::new(no_list))
        .unwrap_err()
        .contains("preset list"));
}

#[test]
fn an_instrument_can_be_a_bank_and_program() {
    let catalog = read(&FONT).unwrap();
    assert_eq!(
        voice_in("8:38", &catalog),
        Ok(Voice {
            bank: 8,
            program: 38
        })
    );
    assert_eq!(
        voice_in(" 128:25 ", &catalog),
        Ok(Voice {
            bank: 128,
            program: 25
        })
    );
    assert!(voice_in("128:25", &catalog).unwrap().is_drums());
    assert!(voice_in("9:38", &catalog)
        .unwrap_err()
        .contains("no preset 9:38"));
    for bad in ["x:1", "8:200", "129:0", "8:", ":3"] {
        assert!(
            voice_in(bad, &catalog)
                .unwrap_err()
                .contains("bank:program"),
            "{bad}"
        );
    }
}

#[test]
fn an_instrument_can_be_a_preset_name_in_any_case() {
    let catalog = read(&FONT).unwrap();
    assert_eq!(
        voice_in("slap bass 2", &catalog),
        Ok(Voice {
            bank: 0,
            program: 37
        })
    );
    assert_eq!(
        voice_in("808/909", &catalog),
        Ok(Voice {
            bank: 128,
            program: 25
        })
    );
    let unknown = voice_in("kazoo", &catalog).unwrap_err();
    assert!(
        unknown.contains("piano") && unknown.contains("bank:program"),
        "{unknown}"
    );
}

#[test]
fn the_names_that_always_worked_still_do() {
    let catalog = general_midi();
    assert_eq!(
        voice_in("piano", &catalog),
        Ok(Voice {
            bank: 0,
            program: 0
        })
    );
    assert_eq!(
        voice_in("drums-jazz", &catalog),
        Ok(Voice {
            bank: 128,
            program: 32
        })
    );
    assert_eq!(
        voice_in("127", &catalog),
        Ok(Voice {
            bank: 0,
            program: 127
        })
    );
    assert!(voice_in("128", &catalog).is_err());
}

#[test]
fn a_sound_the_soundfont_lacks_is_refused_and_not_played_as_silence() {
    // A SoundFont with no drum bank, and no kit 32.
    let melodic = read(&[("Piano", 0, 0), ("Bass", 32, 0)]).unwrap();
    assert!(voice_in("drums", &melodic)
        .unwrap_err()
        .contains("no preset 128:0"));
    assert!(voice_in("piano", &melodic).is_ok());
    assert!(voice_in("trumpet", &melodic)
        .unwrap_err()
        .contains("no preset 0:56"));
    let preset = Preset {
        bank: 0,
        program: 3,
        name: "x".into(),
    };
    assert_eq!(
        preset.voice(),
        Voice {
            bank: 0,
            program: 3
        }
    );
}
