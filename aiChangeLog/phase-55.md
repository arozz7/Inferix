# Phase 55 - accompany names its parts

Found while testing a sung clip: `mode: accompany` (phase 50) sent the `complete` task with no
`track`, and the model gave the clip back almost unchanged (0.99 of its level, band at rms 0.018).

- `src/server/media/music_process.rs`: `ACCOMPANY_TRACKS = "drums | bass | guitar | keyboard"` is sent
  as `track` (names joined by ` | `, which `ace-synth` splits on).
- `src/server/media/music_tests.rs`: the accompany request test checks `track`.
- README "What `accompany` does" corrected (the result is not guaranteed to be the backing alone);
  `docs/music-tempo-test.md` has the measurements.

Risks: the clip can still be partly present in the result (about a quarter of its level in the sung
test); the parts are fixed. A field for them is a possible later change.
