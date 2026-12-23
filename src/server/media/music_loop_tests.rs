use super::music_loop::{as_loop, cut, read, write, Pcm, FADE_SECONDS, SKIP_SECONDS};

/// Low, so that a test's "seconds" are a handful of samples.
const RATE: u32 = 100;
const SECONDS: f64 = 10.0;

fn skip() -> usize {
    (SKIP_SECONDS * f64::from(RATE)) as usize
}

fn fade() -> usize {
    (FADE_SECONDS * f64::from(RATE)) as usize
}

const LENGTH: usize = 1000;

/// A stereo track whose value says where in the track a sample came from.
fn track(frames: usize) -> Pcm {
    let samples = (0..frames)
        .flat_map(|frame| [frame as i16, -(frame as i16)])
        .collect();
    Pcm {
        rate: RATE,
        channels: 2,
        samples,
    }
}

fn left(pcm: &Pcm, frame: usize) -> i16 {
    pcm.samples[frame * 2]
}

#[test]
fn a_loop_is_exactly_as_long_as_asked() {
    let looped = cut(&track(3000), SECONDS).unwrap();
    assert_eq!(looped.samples.len(), LENGTH * 2);
}

#[test]
fn a_loop_starts_with_the_sample_that_followed_its_last_one() {
    let source = track(3000);
    let looped = cut(&source, SECONDS).unwrap();
    assert_eq!(
        left(&looped, LENGTH - 1),
        left(&source, skip() + LENGTH - 1)
    );
    assert_eq!(left(&looped, 0), left(&source, skip() + LENGTH));
}

#[test]
fn past_the_fade_the_track_is_untouched() {
    let source = track(3000);
    let looped = cut(&source, SECONDS).unwrap();
    for frame in [fade(), fade() + 1, LENGTH / 2, LENGTH - 1] {
        assert_eq!(left(&looped, frame), left(&source, skip() + frame));
    }
}

#[test]
fn a_blend_that_would_clip_turns_the_whole_loop_down() {
    let mut source = track(3000);
    source.samples.fill(30_000);
    let looped = cut(&source, SECONDS).unwrap();
    // Two equal signals at equal power peak at the square root of two.
    assert_eq!(*looped.samples.iter().max().unwrap(), i16::MAX);
    let untouched = left(&looped, LENGTH - 1);
    assert!((23_100..23_250).contains(&untouched), "{untouched}");
}

#[test]
fn a_track_too_short_to_cut_a_loop_from_is_refused() {
    assert!(cut(&track(skip() + LENGTH + fade() - 1), SECONDS).is_err());
    assert!(cut(&track(skip() + LENGTH + fade()), SECONDS).is_ok());
}

#[test]
fn a_wav_reads_back_as_it_was_written() {
    let source = track(50);
    assert_eq!(read(&write(&source)).unwrap(), source);
}

#[test]
fn chunks_that_are_not_audio_are_stepped_over() {
    let plain = write(&track(50));
    let mut tagged = plain[..12].to_vec();
    tagged.extend_from_slice(b"LIST\x03\x00\x00\x00abc\x00");
    tagged.extend_from_slice(&plain[12..]);
    assert_eq!(read(&tagged).unwrap(), track(50));
}

#[test]
fn audio_that_is_not_16_bit_pcm_is_refused() {
    let mut float = write(&track(50));
    float[20] = 3;
    assert!(read(&float).is_err());
    let mut wide = write(&track(50));
    wide[34] = 24;
    assert!(read(&wide).is_err());
    assert!(read(b"not a wav").is_err());
}

#[test]
fn a_wav_is_made_into_a_wav_of_the_loop() {
    let looped = as_loop(&write(&track(3000)), SECONDS, false).unwrap();
    assert_eq!(read(&looped).unwrap(), cut(&track(3000), SECONDS).unwrap());
}

/// A stereo float track whose value says where it came from, as a 32-bit float WAV.
fn float_wav(frames: usize) -> Vec<u8> {
    let samples = (0..frames)
        .flat_map(|frame| [frame as f32 / 10_000.0, -(frame as f32) / 10_000.0])
        .collect();
    super::music_wav::write(
        &super::music_wav::Audio {
            rate: RATE,
            channels: 2,
            samples,
        },
        super::music_wav::Depth::Float32,
    )
}

#[test]
fn a_float_loop_is_as_long_as_asked_and_joins_like_the_16_bit_one() {
    let wav = float_wav(3000);
    let looped = super::music_wav::read(&as_loop(&wav, SECONDS, true).unwrap()).unwrap();
    assert_eq!(looped.samples.len(), LENGTH * 2);
    let at = |frame: usize| looped.samples[frame * 2];
    // The first sample is the one that followed the last; past the fade it is the track.
    assert!((at(0) - (skip() + LENGTH) as f32 / 10_000.0).abs() < 1e-6);
    assert!((at(LENGTH - 1) - (skip() + LENGTH - 1) as f32 / 10_000.0).abs() < 1e-6);
}

#[test]
fn a_float_loop_comes_back_as_floating_point() {
    let wav = as_loop(&float_wav(3000), SECONDS, true).unwrap();
    assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 3);
    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 32);
}

#[test]
fn a_16_bit_loop_is_the_same_as_before() {
    let wav = write(&track(3000));
    let plain = as_loop(&wav, SECONDS, false).unwrap();
    assert_eq!(plain.to_vec(), write(&cut(&track(3000), SECONDS).unwrap()));
}
