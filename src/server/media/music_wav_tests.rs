use super::music_wav::*;

fn tone(amplitude: f32) -> Audio {
    let samples = (0..4800)
        .flat_map(|i| {
            let v = amplitude * (i as f32 * 0.05).sin();
            [v, -v]
        })
        .collect();
    Audio {
        rate: 48000,
        channels: 2,
        samples,
    }
}

#[test]
fn each_depth_reads_back_what_was_written() {
    let audio = tone(0.5);
    for (depth, tolerance) in [
        (Depth::Float32, 0.0),
        (Depth::Bits24, 1.0e-6),
        (Depth::Bits16, 1.0e-4),
    ] {
        let back = read(&write(&audio, depth)).unwrap();
        assert_eq!((back.rate, back.channels), (48000, 2));
        let worst = audio
            .samples
            .iter()
            .zip(&back.samples)
            .fold(0.0f32, |w, (a, b)| w.max((a - b).abs()));
        assert!(worst <= tolerance, "{depth:?} differs by {worst}");
    }
}

#[test]
fn the_header_names_the_depth_and_the_sample_format() {
    let audio = tone(0.1);
    for (depth, bits, tag) in [
        (Depth::Bits16, 16, 1),
        (Depth::Bits24, 24, 1),
        (Depth::Float32, 32, 3),
    ] {
        let wav = write(&audio, depth);
        assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), tag);
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), bits);
        assert_eq!(wav.len(), 44 + audio.samples.len() * usize::from(bits / 8));
    }
}

#[test]
fn a_loud_track_is_turned_down_to_the_ceiling() {
    let mut audio = tone(1.0);
    assert!(limit_peak(&mut audio, -1.0));
    let db = 20.0 * f64::from(peak(&audio)).log10();
    assert!((db + 1.0).abs() < 0.001, "peak is {db} dBFS");
}

#[test]
fn a_quiet_track_is_left_alone() {
    let mut audio = tone(0.1);
    let before = audio.clone();
    assert!(!limit_peak(&mut audio, -1.0));
    assert_eq!(audio, before);
}

#[test]
fn silence_is_not_divided_by_zero() {
    let mut audio = Audio {
        rate: 48000,
        channels: 2,
        samples: vec![0.0; 100],
    };
    assert!(!limit_peak(&mut audio, -3.0));
}

#[test]
fn finishing_gives_the_depth_and_the_peak_asked_for() {
    let wav = write(&tone(1.0), Depth::Bits16);
    let how = Finish {
        depth: Depth::Bits24,
        peak_dbfs: Some(-3.0),
    };
    let out = finish(&wav, how).unwrap();
    assert_eq!(u16::from_le_bytes([out[34], out[35]]), 24);
    let db = 20.0 * f64::from(peak(&read(&out).unwrap())).log10();
    assert!((db + 3.0).abs() < 0.01, "peak is {db} dBFS");
}

#[test]
fn dither_makes_the_same_file_every_time() {
    let audio = tone(0.3);
    assert_eq!(write(&audio, Depth::Bits16), write(&audio, Depth::Bits16));
}

#[test]
fn a_file_that_is_not_a_wav_is_refused() {
    assert!(read(b"OggS and so on, not a RIFF file").is_err());
    assert!(read(&[]).is_err());
}

#[test]
fn only_16_24_and_32_are_depths() {
    assert!(Depth::from_bits(24).is_some());
    assert!(Depth::from_bits(8).is_none());
    assert!(Depth::from_bits(20).is_none());
}

#[test]
fn nothing_asked_means_nothing_to_do() {
    assert!(!Finish::default().is_needed());
    assert!(Finish {
        peak_dbfs: Some(-1.0),
        ..Finish::default()
    }
    .is_needed());
}
