//! The splice leaves the recording alone outside the edit, and sets a sane level inside it.

use super::music_loop::Pcm;
use super::notes_patch::{parse_notes, program_for, splice, Note, Window};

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
    assert_eq!(program_for("piano"), Ok(0));
    assert_eq!(program_for("bass"), Ok(32));
    assert_eq!(program_for("127"), Ok(127));
    assert!(program_for("128").is_err());
    assert!(program_for("kazoo").unwrap_err().contains("piano"));
}
