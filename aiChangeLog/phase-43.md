# Phase 43: a guide to what to use for every capability

## Done so far (exporter)

- `scripts/eval/common/capabilities.py`: `build(notes, generated)` turns curated notes into
  `capability-profiles.json` (schema 1) and `render(data)` into `docs/what-to-use.md`.
  Checks: capability in the vocabulary, licence in the four categories, a basis for every
  candidate, no model twice in one capability, no local paths. List order is the rank.
- `scripts/eval/capability-notes.toml`: the owner's blind-test findings per capability
  (`image.generate`, `image.edit`, `image.text`), each with the evidence it rests on.
- `capabilities export --notes ... --out ... --page ...` command in `scripts/eval/evaluate.py`.
- `docs/capability-profiles.example.json` (made-up numbers, for the Rust tests),
  `docs/what-to-use.md` (generated).
- Vocabulary gained `image.text` (pictures with exact words), which the tests showed is a
  different skill from `image.generate`.
- Tests: `tests/test_capabilities.py` (11).

## Still to do

- Rust: `[profiles] capabilities_file`, `GET /v1/capabilities`, `GET /v1/recommend`.
- Notes for the other media (upscale, speech, music, video, mesh) after their tests.
- Stale detection for media files (phase D of the plan).

## Assumptions and risks

- Rankings rest on one person's blind picks, a few prompts per kind, one picture each.
  Every candidate carries its basis so a reader can judge.
- Model names in the notes must match `[[media.models]]` names in the config; a name that
  is not configured is left out by the server, not an error.
