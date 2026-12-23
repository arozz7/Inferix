//! What each way of working from a clip asks ACE-Step to do.

use super::music_clip::{plan, ClipOptions, Mode, Plan, Task};
use super::music_loop::Pcm;
use super::music_upload::{decode_args, Container};

/// A clip of `seconds`, at a rate low enough to keep the tests quick. Every sample is `value`.
fn clip(seconds: f64, value: i16) -> Pcm {
    Pcm {
        rate: 100,
        channels: 2,
        samples: vec![value; (seconds * 200.0) as usize],
    }
}

fn options(mode: Mode) -> ClipOptions {
    ClipOptions {
        mode,
        duration: None,
        start: None,
        end: None,
        strength: None,
        instrument: None,
    }
}

fn planned(options: ClipOptions, clips: Vec<Pcm>) -> Plan {
    plan(&options, clips).unwrap()
}

fn refused(options: ClipOptions, clips: Vec<Pcm>) -> String {
    plan(&options, clips).unwrap_err()
}

#[test]
fn extending_starts_three_seconds_before_the_clip_ends() {
    let ask = ClipOptions {
        duration: Some(75.0),
        ..options(Mode::Extend)
    };
    let plan = planned(ask, vec![clip(30.0, 1)]);
    assert_eq!(
        plan.work.task,
        Task::Repaint {
            start: 27.0,
            end: 75.0
        }
    );
    assert_eq!(plan.seconds, Some(75.0));
}

#[test]
fn an_extension_without_a_length_adds_thirty_seconds() {
    let plan = planned(options(Mode::Extend), vec![clip(20.0, 1)]);
    assert_eq!(plan.seconds, Some(50.0));
}

#[test]
fn an_extension_has_to_be_longer_than_the_clip() {
    let ask = ClipOptions {
        duration: Some(32.0),
        ..options(Mode::Extend)
    };
    assert!(refused(ask, vec![clip(30.0, 1)]).contains("duration_seconds"));
}

#[test]
fn replacing_rewrites_the_part_that_was_named() {
    let ask = ClipOptions {
        start: Some(10.0),
        end: Some(20.0),
        ..options(Mode::Replace)
    };
    let plan = planned(ask, vec![clip(30.0, 1)]);
    assert_eq!(
        plan.work.task,
        Task::Repaint {
            start: 10.0,
            end: 20.0
        }
    );
    assert_eq!(plan.seconds, Some(30.0));
}

#[test]
fn the_part_to_replace_has_to_lie_inside_the_clip() {
    for (start, end) in [
        (None, Some(20.0)),
        (Some(10.0), None),
        (Some(-1.0), Some(5.0)),
        (Some(20.0), Some(10.0)),
        (Some(10.0), Some(31.0)),
        (Some(f64::NAN), Some(20.0)),
    ] {
        let ask = ClipOptions {
            start,
            end,
            ..options(Mode::Replace)
        };
        refused(ask, vec![clip(30.0, 1)]);
    }
}

#[test]
fn restyling_covers_the_clip_at_the_given_strength() {
    let plan = planned(options(Mode::Restyle), vec![clip(30.0, 1)]);
    assert_eq!(plan.work.task, Task::Cover { strength: 0.6 });
    assert!(plan.work.reference.is_none());

    let ask = ClipOptions {
        strength: Some(0.9),
        ..options(Mode::Restyle)
    };
    let plan = planned(ask, vec![clip(30.0, 1)]);
    assert_eq!(plan.work.task, Task::Cover { strength: 0.9 });
}

#[test]
fn a_second_clip_gives_a_restyle_its_sound() {
    let plan = planned(options(Mode::Restyle), vec![clip(30.0, 1), clip(12.0, 2)]);
    assert_eq!(plan.work.source.unwrap().samples[0], 1);
    assert_eq!(plan.work.reference.unwrap().samples[0], 2);
}

#[test]
fn strength_is_between_nought_and_one() {
    let ask = ClipOptions {
        strength: Some(1.5),
        ..options(Mode::Restyle)
    };
    assert!(refused(ask, vec![clip(30.0, 1)]).contains("strength"));
}

#[test]
fn matching_composes_a_new_track_with_the_clip_as_reference() {
    let plan = planned(options(Mode::Match), vec![clip(30.0, 7)]);
    assert_eq!(plan.work.task, Task::Compose);
    assert!(plan.work.source.is_none());
    assert_eq!(plan.work.reference.unwrap().samples[0], 7);
    // Its length is chosen like any new track's.
    assert_eq!(plan.seconds, None);
}

#[test]
fn merging_lays_the_clips_out_with_a_gap_and_rewrites_across_it() {
    let plan = planned(options(Mode::Merge), vec![clip(30.0, 1), clip(20.0, 2)]);
    // Four seconds come off the end of the first clip and the start of the second, eight
    // seconds of silence go between them, and four seconds either side are rewritten too.
    assert_eq!(
        plan.work.task,
        Task::Repaint {
            start: 22.0,
            end: 38.0
        }
    );
    assert_eq!(plan.seconds, Some(50.0));
    let joined = plan.work.source.unwrap();
    let at = |second: f64| joined.samples[(second * 200.0) as usize];
    assert_eq!(joined.samples.len(), 50 * 200);
    assert_eq!((at(25.9), at(26.0), at(33.9), at(34.0)), (1, 0, 0, 2));
}

#[test]
fn adding_an_instrument_writes_it_against_the_whole_clip() {
    let ask = ClipOptions {
        instrument: Some("drums".into()),
        ..options(Mode::Add)
    };
    let plan = planned(ask, vec![clip(30.0, 3)]);
    assert_eq!(
        plan.work.task,
        Task::Layer {
            instrument: "drums"
        }
    );
    assert_eq!(plan.work.source.unwrap().samples[0], 3);
    assert_eq!(plan.seconds, Some(30.0));
}

#[test]
fn an_accompaniment_is_written_against_the_whole_clip() {
    let plan = planned(options(Mode::Accompany), vec![clip(20.0, 5)]);
    assert_eq!(
        plan.work.task,
        Task::Accompany {
            parts: vec!["drums", "bass", "guitar", "keyboard"]
        }
    );
    assert_eq!(plan.work.source.unwrap().samples[0], 5);
    assert_eq!(plan.work.reference, None.map(std::sync::Arc::new));
    assert_eq!(plan.seconds, Some(20.0));
    refused(options(Mode::Accompany), vec![]);
    refused(options(Mode::Accompany), vec![clip(20.0, 1), clip(20.0, 2)]);
}

fn accompany_with(parts: &str) -> ClipOptions {
    ClipOptions {
        instrument: Some(parts.into()),
        ..options(Mode::Accompany)
    }
}

#[test]
fn an_accompaniment_can_name_its_parts() {
    let plan = planned(accompany_with("Strings, synth"), vec![clip(20.0, 1)]);
    assert_eq!(
        plan.work.task,
        Task::Accompany {
            parts: vec!["strings", "synth"]
        }
    );
}

#[test]
fn a_part_named_twice_is_written_once() {
    let plan = planned(accompany_with("drums,bass, drums"), vec![clip(20.0, 1)]);
    assert_eq!(
        plan.work.task,
        Task::Accompany {
            parts: vec!["drums", "bass"]
        }
    );
}

#[test]
fn an_unknown_part_is_refused_with_the_ones_there_are() {
    let said = refused(accompany_with("drums, kazoo"), vec![clip(20.0, 1)]);
    assert!(
        said.contains("kazoo") && said.contains("woodwinds"),
        "{said}"
    );
}

#[test]
fn an_accompaniment_has_at_least_two_parts() {
    let said = refused(accompany_with("drums"), vec![clip(20.0, 1)]);
    assert!(
        said.contains("at least 2") && said.contains("`add`"),
        "{said}"
    );
    refused(accompany_with("drums, drums"), vec![clip(20.0, 1)]);
}

#[test]
fn an_accompaniment_has_at_most_six_parts() {
    let seven = "drums, bass, guitar, keyboard, strings, synth, brass";
    assert!(refused(accompany_with(seven), vec![clip(20.0, 1)]).contains("at most 6"));
    let six = "drums, bass, guitar, keyboard, strings, synth";
    planned(accompany_with(six), vec![clip(20.0, 1)]);
}

#[test]
fn the_instrument_has_to_be_one_that_is_known() {
    for instrument in [None, Some("kazoo".to_string()), Some(String::new())] {
        let ask = ClipOptions {
            instrument,
            ..options(Mode::Add)
        };
        assert!(refused(ask, vec![clip(30.0, 1)]).contains("drums, bass"));
    }
    let ask = ClipOptions {
        instrument: Some("drums".into()),
        ..options(Mode::Extend)
    };
    assert!(refused(ask, vec![clip(30.0, 1)]).contains("`instrument`"));
}

#[test]
fn every_mode_wants_its_own_number_of_clips() {
    refused(options(Mode::Merge), vec![clip(30.0, 1)]);
    refused(options(Mode::Extend), vec![]);
    refused(options(Mode::Match), vec![clip(30.0, 1), clip(30.0, 2)]);
}

#[test]
fn clips_that_are_too_short_or_too_long_are_refused() {
    assert!(refused(options(Mode::Extend), vec![clip(3.0, 1)]).contains("at least"));
    assert!(refused(options(Mode::Match), vec![clip(601.0, 1)]).contains("at most"));
    assert!(refused(options(Mode::Merge), vec![clip(400.0, 1), clip(300.0, 2)]).contains("600"));
}

#[test]
fn an_option_of_another_mode_is_refused_rather_than_ignored() {
    let ask = ClipOptions {
        start: Some(5.0),
        ..options(Mode::Extend)
    };
    assert!(refused(ask, vec![clip(30.0, 1)]).contains("`start`"));
    let ask = ClipOptions {
        strength: Some(0.5),
        ..options(Mode::Merge)
    };
    assert!(refused(ask, vec![clip(30.0, 1), clip(30.0, 2)]).contains("`strength`"));
    let ask = ClipOptions {
        duration: Some(60.0),
        ..options(Mode::Restyle)
    };
    assert!(refused(ask, vec![clip(30.0, 1)]).contains("`duration_seconds`"));
}

#[test]
fn a_file_is_known_by_how_it_starts() {
    let cases: [(&[u8], Option<Container>); 7] = [
        (b"RIFF\x10\0\0\0WAVEfmt ", Some(Container::Wav)),
        (b"OggS\0\x02", Some(Container::Ogg)),
        (b"fLaC\0\0", Some(Container::Flac)),
        (b"ID3\x04\0", Some(Container::Mp3)),
        (&[0xFF, 0xFB, 0x90, 0x00], Some(Container::Mp3)),
        (b"#EXTM3U\nfile:///etc/passwd", None),
        (b"", None),
    ];
    for (bytes, expected) in cases {
        assert_eq!(Container::of(bytes), expected, "{bytes:?}");
    }
}

#[test]
fn ffmpeg_is_told_the_format_and_may_read_nothing_but_the_upload() {
    let args = decode_args(Container::Ogg).join(" ");
    assert!(args.contains("-protocol_whitelist pipe -f ogg -i pipe:0"));
    assert!(args.contains("-ar 48000 -ac 2"));
}
