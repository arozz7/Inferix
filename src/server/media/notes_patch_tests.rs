//! The splice leaves the recording alone outside the edit, and sets a sane level inside it.

use super::music_loop::Pcm;
use super::notes_patch::{
    blank, check_drum_pitches, parse_notes, parts_of, splice, Note, Voice, Window,
};
use super::notes_voices::{general_midi, voice_for};

const RATE: u32 = 1000;

/// Twenty seconds of stereo audio whose samples are `value(seconds)`.
fn audio(value: impl Fn(f64) -> i16) -> Pcm {
    let samples = (0..20 * RATE)
        .flat_map(|frame| [value(f64::from(frame) / f64::from(RATE)); 2])
        .collect();
    Pcm {
        rate: RATE,
        channels: 2,
        samples,
    }
}

fn window() -> Window {
    Window::new(10.0, 12.0, 20.0).unwrap()
}

fn at(pcm: &Pcm, seconds: f64) -> i16 {
    pcm.samples[(seconds * f64::from(RATE)).round() as usize * 2]
}

#[test]
fn every_sample_outside_the_edit_and_its_fades_is_untouched() {
    let recording = audio(|t| (t * 700.0) as i16);
    let result = splice(&recording, &audio(|_| 5000), window());
    let (from, to) = (9849 * 2, 12251 * 2);
    assert_eq!(result.samples[..from], recording.samples[..from]);
    assert_eq!(result.samples[to..], recording.samples[to..]);
}

#[test]
fn the_result_is_as_long_as_the_recording() {
    let recording = audio(|_| 3000);
    let short = Pcm {
        samples: vec![3000; 100],
        ..audio(|_| 0)
    };
    let result = splice(&recording, &short, window());
    assert_eq!(result.samples.len(), recording.samples.len());
}

#[test]
fn inside_the_edit_only_the_notes_are_heard() {
    let recording = audio(|_| 3000);
    let result = splice(&recording, &audio(|_| -3000), window());
    for seconds in [9.98, 10.0, 11.0, 12.0, 12.12] {
        assert_eq!(at(&result, seconds), -3000, "at {seconds}");
    }
}

#[test]
fn the_fades_have_no_jumps() {
    let recording = audio(|_| 3000);
    let result = splice(&recording, &audio(|_| -3000), window());
    let left: Vec<i16> = result.samples.iter().step_by(2).copied().collect();
    let steepest = left
        .windows(2)
        .map(|pair| (i32::from(pair[1]) - i32::from(pair[0])).abs())
        .max()
        .unwrap();
    // The shortest fade is 120 samples at this rate, for a change of 6000.
    assert!(steepest <= 60, "a jump of {steepest}");
}

#[test]
fn the_notes_are_brought_to_the_level_of_the_recording() {
    let result = splice(&audio(|_| 6000), &audio(|_| 3000), window());
    assert_eq!(at(&result, 11.0), 6000);
}

#[test]
fn notes_written_into_a_rest_take_their_level_from_around_it() {
    let recording = audio(|t| if (9.5..12.5).contains(&t) { 0 } else { 6000 });
    let result = splice(&recording, &audio(|_| 3000), window());
    assert_eq!(at(&result, 11.0), 6000);
}

#[test]
fn taking_every_note_away_leaves_silence_and_no_amplified_noise() {
    let faint = audio(|_| 40);
    let result = splice(&audio(|_| 6000), &faint, window());
    assert_eq!(at(&result, 11.0), 40);
}

#[test]
fn the_gain_has_a_limit() {
    let result = splice(&audio(|_| 30000), &audio(|_| 500), window());
    assert_eq!(at(&result, 11.0), 2000);
}

#[test]
fn an_edit_at_the_very_start_needs_no_fade_in() {
    let recording = audio(|_| 3000);
    let first = Window::new(0.0, 2.0, 20.0).unwrap();
    let result = splice(&recording, &audio(|_| -3000), first);
    assert_eq!(at(&result, 0.0), -3000);
}

#[test]
fn a_window_has_to_lie_inside_the_recording() {
    for (start, end) in [
        (-1.0, 5.0),
        (5.0, 25.0),
        (8.0, 8.0),
        (9.0, 3.0),
        (f64::NAN, 5.0),
    ] {
        assert!(Window::new(start, end, 20.0).is_err(), "{start} to {end}");
    }
}

#[test]
fn a_note_still_ringing_when_the_edit_begins_is_played() {
    let note = |start, end| Note {
        start,
        end,
        pitch: 60,
        velocity: 100,
        bends: vec![],
    };
    let notes = vec![
        note(2.0, 3.0),
        note(9.0, 10.5),
        note(11.0, 11.5),
        note(15.0, 16.0),
    ];
    let audible = window().audible(notes);
    assert_eq!(audible, vec![note(9.0, 10.5), note(11.0, 11.5)]);
}

#[test]
fn notes_are_read_from_json_with_a_velocity_of_100_unless_given() {
    let notes = parse_notes(br#"[{"start": 1, "end": 1.5, "pitch": 64}]"#).unwrap();
    assert_eq!(notes[0].velocity, 100);
    assert!(parse_notes(b"[]").unwrap().is_empty());
}

#[test]
fn notes_that_cannot_be_played_are_refused() {
    for json in [
        "not json",
        r#"{"start": 1}"#,
        r#"[{"start": 1, "end": 2, "pitch": 128}]"#,
        r#"[{"start": 1, "end": 2, "pitch": 60, "velocity": 0}]"#,
        r#"[{"start": 2, "end": 1, "pitch": 60}]"#,
        r#"[{"start": -1, "end": 1, "pitch": 60}]"#,
    ] {
        assert!(parse_notes(json.as_bytes()).is_err(), "{json}");
    }
    let many = vec![r#"{"start":1,"end":2,"pitch":60}"#; 20_001].join(",");
    assert!(parse_notes(format!("[{many}]").as_bytes())
        .unwrap_err()
        .contains("20000"));
}

#[test]
fn an_instrument_is_a_name_or_a_program_number() {
    let melodic = |program| Ok(Voice { bank: 0, program });
    assert_eq!(voice_for("piano"), melodic(0));
    assert_eq!(voice_for("bass"), melodic(32));
    assert_eq!(voice_for("127"), melodic(127));
    assert!(voice_for("128").is_err());
    assert!(voice_for("kazoo").unwrap_err().contains("piano"));
}

#[test]
fn drums_are_bank_128_and_a_kit_is_chosen_by_name() {
    let kit = |program| Ok(Voice { bank: 128, program });
    assert_eq!(voice_for("drums"), kit(0));
    assert_eq!(voice_for("drums-room"), kit(8));
    assert_eq!(voice_for("drums-power"), kit(16));
    assert_eq!(voice_for("drums-electronic"), kit(24));
    assert_eq!(voice_for("drums-jazz"), kit(32));
    assert_eq!(voice_for("drums-brush"), kit(40));
    assert_eq!(voice_for("drums-orchestra"), kit(48));
    assert!(voice_for("drums").unwrap().is_drums());
    assert!(!voice_for("piano").unwrap().is_drums());
}

#[test]
fn the_error_for_an_unknown_instrument_names_the_drum_kits_too() {
    let error = voice_for("kazoo").unwrap_err();
    assert!(error.contains("drums-power"), "{error}");
}

#[test]
fn drum_notes_have_to_be_in_the_general_midi_drum_range() {
    let hit = |pitch| Note {
        start: 0.0,
        end: 0.2,
        pitch,
        velocity: 100,
        bends: vec![],
    };
    assert!(check_drum_pitches(&[hit(27), hit(36), hit(38), hit(87)]).is_ok());
    let low = check_drum_pitches(&[hit(36), hit(26)]).unwrap_err();
    assert!(low.contains("note 1") && low.contains("27 to 87"), "{low}");
    assert!(check_drum_pitches(&[hit(88)]).is_err());
}

#[test]
fn with_no_recording_the_notes_play_over_silence_of_the_length_asked() {
    let silence = blank(2.5).unwrap();

    assert_eq!((silence.rate, silence.channels), (48_000, 2));
    assert_eq!(silence.samples.len(), 2 * 120_000);
    assert!(silence.samples.iter().all(|&s| s == 0));
}

#[test]
fn a_blank_recording_has_limits() {
    for length in [0.0, 0.05, -1.0, 601.0, f64::NAN, f64::INFINITY] {
        assert!(blank(length).is_err(), "{length}");
    }
    assert!(blank(0.1).is_ok());
    assert!(blank(600.0).is_ok());
}

#[test]
fn notes_over_silence_come_out_at_the_level_they_were_played() {
    // No recording to match: the gain is 1, so the played samples are kept as they are.
    let length = 4.0;
    let silence = blank(length).unwrap();
    let whole = Window::new(0.0, length, length).unwrap();
    let played = Pcm {
        rate: silence.rate,
        channels: silence.channels,
        samples: vec![1234; silence.samples.len()],
    };

    let result = splice(&silence, &played, whole);

    assert_eq!(result.samples.len(), silence.samples.len());
    assert_eq!(result.samples[silence.samples.len() / 2], 1234);
    assert_eq!(result.samples[0], 1234);
}

const ONE_NOTE: &str = r#"[{"start": 0, "end": 1, "pitch": 60}]"#;
const HIGH_NOTE: &str = r#"[{"start": 0, "end": 1, "pitch": 100}]"#;
const KICK: &str = r#"[{"start": 0, "end": 0.2, "pitch": 36}]"#;

#[test]
fn one_instrument_is_notes_with_an_instrument() {
    let parts = parts_of(&general_midi(), Some(ONE_NOTE), Some("piano"), None).unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(
        parts[0].voice,
        Voice {
            bank: 0,
            program: 0
        }
    );
    assert_eq!(parts[0].notes.len(), 1);
}

#[test]
fn several_instruments_are_a_list_of_tracks() {
    let tracks = format!(
        r#"[{{"instrument": "bass", "notes": {ONE_NOTE}}}, {{"instrument": "drums", "notes": {KICK}}}]"#
    );
    let parts = parts_of(&general_midi(), None, None, Some(&tracks)).unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].voice.program, 32);
    assert!(parts[1].voice.is_drums());
}

#[test]
fn tracks_and_single_notes_cannot_be_mixed() {
    let tracks = format!(r#"[{{"instrument": "piano", "notes": {ONE_NOTE}}}]"#);
    assert!(parts_of(
        &general_midi(),
        Some(ONE_NOTE),
        Some("piano"),
        Some(&tracks)
    )
    .is_err());
    assert!(parts_of(&general_midi(), Some(ONE_NOTE), None, Some(&tracks)).is_err());
    assert!(parts_of(&general_midi(), None, None, None)
        .unwrap_err()
        .contains("tracks"));
    assert!(parts_of(&general_midi(), Some(ONE_NOTE), None, None)
        .unwrap_err()
        .contains("`instrument`"));
}

#[test]
fn a_bad_track_is_named_by_its_position() {
    let tracks = format!(
        r#"[{{"instrument": "piano", "notes": {ONE_NOTE}}}, {{"instrument": "kazoo", "notes": []}}]"#
    );
    assert!(parts_of(&general_midi(), None, None, Some(&tracks))
        .unwrap_err()
        .starts_with("track 1:"));

    let pitched_drums = format!(
        r#"[{{"instrument": "piano", "notes": {ONE_NOTE}}}, {{"instrument": "drums", "notes": {HIGH_NOTE}}}]"#
    );
    let error = parts_of(&general_midi(), None, None, Some(&pitched_drums)).unwrap_err();
    assert!(
        error.starts_with("track 1:") && error.contains("27 to 87"),
        "{error}"
    );
}

#[test]
fn the_number_of_tracks_and_of_notes_is_limited() {
    assert!(parts_of(&general_midi(), None, None, Some("[]")).is_err());
    let track = format!(r#"{{"instrument": "piano", "notes": {ONE_NOTE}}}"#);
    let seventeen = vec![track; 17].join(",");
    assert!(parts_of(&general_midi(), None, None, Some(&format!("[{seventeen}]"))).is_err());

    let note = r#"{"start":1,"end":2,"pitch":60}"#;
    let half = vec![note; 10_001].join(",");
    let two = format!(
        r#"[{{"instrument":"piano","notes":[{half}]}},{{"instrument":"bass","notes":[{half}]}}]"#
    );
    assert!(parts_of(&general_midi(), None, None, Some(&two))
        .unwrap_err()
        .contains("20000"));
}

#[test]
fn a_note_may_bend_and_is_sent_back_without_bends_when_it_does_not() {
    let notes = parse_notes(
        br#"[{"start": 0, "end": 1, "pitch": 60, "bends": [0, 0.5, -1.25]},
            {"start": 1, "end": 2, "pitch": 62}]"#,
    )
    .unwrap();
    assert_eq!(notes[0].bends, [0.0, 0.5, -1.25]);
    assert!(notes[1].bends.is_empty());

    let sent = serde_json::to_value(&notes).unwrap();
    assert_eq!(sent[0]["bends"], serde_json::json!([0.0, 0.5, -1.25]));
    assert!(sent[1].get("bends").is_none(), "{sent}");
}

#[test]
fn bends_beyond_what_a_synth_can_play_are_refused() {
    let note =
        |bends: &str| format!(r#"[{{"start": 0, "end": 1, "pitch": 60, "bends": {bends}}}]"#);
    assert!(parse_notes(note("[12, -12]").as_bytes()).is_ok());
    assert!(parse_notes(note("[12.5]").as_bytes())
        .unwrap_err()
        .contains("bends"));
    assert!(parse_notes(note("[\"up\"]").as_bytes()).is_err());
    let many = vec!["0"; 2_001].join(",");
    assert!(parse_notes(note(&format!("[{many}]")).as_bytes()).is_err());
}

#[test]
fn a_drum_is_not_bent() {
    let tracks = r#"[{"instrument": "drums", "notes": [{"start": 0, "end": 0.2, "pitch": 36, "bends": [1, 2]}]}]"#;
    let parts = parts_of(&general_midi(), None, None, Some(tracks)).unwrap();
    assert!(parts[0].notes[0].bends.is_empty());
}
