# Phase 52 - bit depth and peak level

## Why
ACE-Step tracks were 16-bit with the highest sample at 0 dBFS (measured), which leaves no
headroom for mastering and can clip in an ogg encoder.

## Changes
- `src/server/media/music_wav.rs` (new): read 16/24-bit integer and 32-bit float WAV, `limit_peak`,
  `write` in a chosen depth (deterministic triangular dither when going to 16 bits), `finish`.
- `src/server/media/music.rs`: request fields `bit_depth` (16, 24, 32) and `peak_dbfs` (-24 to 0);
  `finish_of` refuses 24/32 with a loop, ogg, or a non-ACE model; `MusicJob.finish`.
- `src/server/media/music_process.rs`: the renderer writes `wav32` (float) when a track is to be
  finished and is not a loop.
- `src/server/routes/music.rs`: a "setting the level" step after the loop and before ogg encoding;
  the reply echoes `bit_depth` and `peak_dbfs`. `music_upload.rs`: both fields are numbers in forms.
- Tests: `music_wav_tests.rs` (10), four more in `music_tests.rs` (86 music tests pass).
- README "File quality"; `docs/music-tempo-test.md` (meter, style tempos, peak, vocal accompany).

## Measured through a scratch server (20 s deep house)
Default 16-bit 0.00 dBFS; 24-bit 0.00; 32-bit float with -3 gave -3.00; 16-bit with -1 gave -1.00;
24-bit with ogg or loop refused with a clear 400.

## Risks
- The peak is a sample peak, not a true peak. 24-bit from a 16-bit source (MusicGen, loops) is refused.
- Default behaviour is unchanged (pass-through), so existing clients see no difference.
