# Phase 57 - planner size and temperature

- `src/server/media/music_planner.rs` (new): `Size` (`4b`, `1.7b`), `Planner { size, temperature }`,
  `parse` (the 1.7b is accepted only if its file is there; temperature 0.1 to 1.5), `model`, `add_to`
  (`lm_temperature`). Tests in `music_planner_tests.rs` (4).
- `src/config/music.rs`: `[media.music.ace] lm_small` (default `acestep-5Hz-lm-1.7B-Q8_0.gguf`);
  `AceConfig` re-exported from `config`.
- `src/server/media/music.rs`: request fields `planner` and `temperature`, refused unless the planner
  composes the track (same rule as `bpm`); `MusicJob.planner`.
- `src/server/media/music_process.rs`: `request_for_composer(job, ace)` takes the model from the planner.
- `src/server/routes/music.rs`, `music_upload.rs`, `catalog.rs`: echo in the reply, `temperature` as a
  form number, `planners` and the new controls in `/v1/media/models`.
- Tests: two in `music_tests.rs` (request for the composer, refusals); 101 music tests pass.
- Download: `acestep-5Hz-lm-1.7B-Q8_0.gguf` (1,975,837,568 bytes, SHA-256 checked). Docs: README
  "Planner and temperature", test notes, registry, prompting guide; the "unreadable key" note corrected
  (flat signs read as the wrong code page).

Risks: whether the 1.7B's wider tempos suit the prompt was not judged; both fields are hints to a model.
