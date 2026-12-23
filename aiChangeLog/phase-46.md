# Phase 46: curated quality order for model recommendations

## Why
`GET /v1/models/recommend` ranked by time per job. The "coding agent" role is judged by the
`tools` job alone, so any model that passes it qualifies and the fastest one won: GLM-4.7-Flash
came first for `agent-coding` although it is weak at most other jobs.

## What changed
- `prefer=quality`: the owner's curated order per role, from `scripts/eval/quality-notes.toml`
  through `quality_order` in `model-profiles.json`. It is the default when the file has an order
  (otherwise `time`, as before). A model missing from the order comes last with a note.
- The reply says `ordered_by`, and for `time` or `speed` adds `curated_first` when the curated
  first choice is not the one ranked first. Each ranked model has `quality_rank` and `basis`.
- A model that cannot start (missing model, drafter or projector file) is excluded as
  `unavailable`; its profile status is `unavailable`. Uses the phase 45 file checks.
- Exporter: `quality_order` section (checked: known roles and models, a basis, no duplicates),
  `--quality FILE`, and `profile_from` for a model that is the same weights run another way
  (inherits results; own files, settings, given speed; folders stripped from settings).
- First curated order written (all roles plus `default`), from job results, the blind page tests
  and the Local LLM Leaderboard.

## Files
| File | Change |
|---|---|
| `src/server/profiles/types.rs` | `QualityEntry`, `Profiles.quality_order`, `order_for(role)` |
| `src/server/profiles/recommend.rs` | `Prefer::Quality`, `ModelState::Unavailable`, `quality_rank`, `basis` |
| `src/server/profiles/serve.rs` | default `prefer`, `ordered_by`, `curated_first`, status `unavailable` |
| `src/server/routes/profiles.rs` | availability check, order passed to the ranking |
| `scripts/eval/common/profile_export.py`, `profiles.py`, `evaluate.py` | quality section, validation, `profile_from`, `--quality` |
| `scripts/eval/quality-notes.toml` | New: the curated order |
| `docs/model-profiles.example.json`, README, `docs/testing.md` | Documentation and sample data |
| tests | 9 Rust tests; 5 Python tests |

## Assumptions and risks
- The curated order is a judgement, written 2026-12-23 from small samples; Q8 and DFlash Glimmer
  are placed on inherited evidence and say so in their caveats.
- An existing `model-profiles.json` without `quality_order` keeps the old behaviour (`time`).
- The route glue (`unavailable` status, availability check) is checked against the running server.
