# Phase 54 - 24-bit and float loops

## Changes
- `src/server/media/music_loop.rs`: the blend is one generic function (`cut_samples`) used by the
  16-bit clip path (`cut`, unchanged result) and by a new float path in `as_loop(wav, seconds,
  float)`, which reads 16/24/32-bit WAV through `music_wav` and returns 32-bit float.
- `src/server/media/music.rs`: the "a loop is made in 16 bits" refusal is gone.
- `src/server/media/music_process.rs`: a loop is rendered as float when it is to be finished.
- `src/server/routes/music.rs`: passes `job.finish.is_needed()` to `as_loop`; the finishing step
  then writes the depth and peak asked for.
- Tests: three in `music_loop_tests.rs` (float loop length and join, float output format, a 16-bit
  loop identical to before); one refusal test changed to an acceptance in `music_tests.rs`.
- README "File quality": loops allowed; clips are read at 16 bits and why that is fine.

## Not changed
Uploaded clips stay 16-bit (`Pcm`), so the identical-outside-the-stretch guarantee of `replace`
stands.
