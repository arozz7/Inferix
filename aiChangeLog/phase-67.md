# Phase 67: play a guide track as a real instrument

`POST /v1/audio/perform`, asked for by a music project that renders its MIDI as dry stems.

## Files

- New: `src/server/media/music_perform.rs` (request checks, padding, fitting the result to the
  guide) and `music_perform_tests.rs`.
- Changed: `music.rs` (`MusicJob::perform`), `music_clip.rs` (`Mode::Perform`, which clients of
  `/v1/audio/music` cannot name; `Task::Perform`), `music_process.rs`, `routes/music.rs`,
  `server/mod.rs`, `catalog.rs` (`perform`), README.

## Behaviour

- The job is a music job: same queue, GPU turn, status, download and cancel.
- ACE-Step's cover starts from the guide (`cover_noise_strength`). `strength` 0 to 1 maps to
  0.5 down to 0.15.
- The guide is padded to at least 10 s and by at least 1 s, and the result cut to the guide's
  exact number of samples, at its rate and channels, and given its level (never clipping).
- `bpm` and `keyscale` are passed to the renderer. With the guide's true values, timing and
  notes measured the same as without them.
- This route takes requests up to 256 MB (the rest of the server: 64 MB).
- `restyle` is unchanged.

## Why not `restyle`

In a trial `restyle` lost the guide's timing and most of its notes at every strength.

## Assumptions and risks

- The strength range comes from three guides (cello line, bass line, guitar chords). Other
  instruments are untried.
- `strength` has four distinct results across its range, because the renderer has few steps.
- A solo line is the weakest case: its note starts measured some tens of milliseconds late.
- A guide in the WAVE_FORMAT_EXTENSIBLE layout is refused, as elsewhere in Inferix.
