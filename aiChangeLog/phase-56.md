# Phase 56 - choose the parts of an accompany

- `src/server/media/music_clip.rs`: `Task::Accompany { parts }`; `accompaniment()` reads `instrument` as a
  comma-separated list, checks the names against `INSTRUMENTS`, drops repeats, needs 2 to 6 parts,
  default `DEFAULT_PARTS` (drums, bass, guitar, keyboard). `instrument` is now allowed with `accompany`.
- `src/server/media/music_process.rs`: `track` is the parts joined with ` | `; the fixed constant is gone.
- Tests: five in `music_clip_tests.rs` (names, repeats, unknown, at least two, at most six), one in
  `music_tests.rs` (the joined string). 95 music tests pass.
- README: the field in the mode table and "What `accompany` does". `docs/music-tempo-test.md`: the
  measurements. `docs/model-registry.md`: the Polyphone list we read and what was not taken.

Measured: one part returns the clip nearly unchanged (0.94), so it is refused; three multi-part
requests gave similar new-sound levels and spectra, so the names are a hint only.
