# Phase 69: cleanups

## Files
- Created: `src/server/media/music_guidance_tests.rs`.
- Moved `clip_job` and the three `guidance_*` tests from `music_tests.rs` to
  `music_guidance_tests.rs`; `Setup` in `music_tests.rs` is now `pub(super)`. `music_tests.rs` was
  over the 600-line soft limit.
- Modified: `src/server/media/mod.rs` (the new test module), `README.md` and `config.example.toml`
  (a warning about `q4_0` for the KV cache).

- Brought to `main`: three commits of music notes that were pushed after pull request #96 had
  merged (`docs/music-prompting-guide.md`, `docs/music-tempo-test.md`, the `accompany` paragraph in
  `README.md`, `aiChangeLog/phase-58.md`).
- `aiChangeLog/phase-62.md` now records the end picture's first run on the GPU.

## Behaviour
No change. The same 116 music tests pass before and after the move.

## Assumptions and risks
- The `q4_0` warning rests on published reports, not on measurements made here.
