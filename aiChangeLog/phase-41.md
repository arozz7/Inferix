# Phase 41: model profiles endpoint

Plan: [docs/plan-phase-41-model-profiles.md](../docs/plan-phase-41-model-profiles.md).

## Phase A: export from the harness

Created:
- `scripts/eval/common/profiles.py`: schema 1, default task words, validation (shape,
  verdicts, roles, and a refusal of anything that looks like a path, key or token).
- `scripts/eval/common/profile_export.py`: reads one sweep and one jobs folder per model,
  describes the model files on disk (size, sha256), splits roles into fit, not fit and
  untested (a role is fit only when all its jobs are good), marks story writer
  `rules-only` until a blind grade is listed, and refuses results measured on a different
  copy of a file unless `--allow-stale`.
- `scripts/eval/model-notes.example.toml` (the local copy, `model-notes.local.toml`, and
  `model-profiles.json` are ignored by git).
- `docs/model-profiles.example.json`: made-up sample data for docs and tests.
- Tests: `test_profiles.py`, `test_profile_export.py`.

Modified:
- `scripts/eval/evaluate.py`: `jobs export`.
- `scripts/eval/common/manifest.py`, `tests/test_manifest.py`: the same change as phase
  39 (model sha256 in manifests), carried here because the exporter uses it.
- `docs/testing.md`, `.gitignore`.

## Phase B: serve it (Rust)

Created:
- `src/config/profiles.rs`: `[profiles] file`.
- `src/server/profiles/types.rs`: the file as read (schema 1; only the fields used to
  choose are typed, the rest passes through), `parse`/`load`.
- `src/server/profiles/recommend.rs` (+ `recommend_tests.rs`): pure ranking (role must be
  fit, model must be current, context and load-time limits, time or speed order, switch
  cost, notes) and `file_state` (size check through an injected lookup).
- `src/server/profiles/serve.rs`: reply shaping (state names, `annotate`, query reading).
- `src/server/routes/profiles.rs`: `GET /v1/models/profiles` and `GET /v1/models/recommend`.

Modified: `src/config/mod.rs`, `src/server/mod.rs` (routes), `src/server/routes/mod.rs`,
`README.md` (Choosing a model), `docs/model-profiles.example.json` (`job_roles`).

Behavior: without `[profiles] file` nothing changes; both routes answer
`{"configured": false}`. The file is read on every request.

## Found by running it

- A live test showed the live default model as stale: its projector sits one folder above
  the model file and the server only looked beside the model. The server now also looks
  beside the configured projector (`search_dirs`, tested).
- Roles rest on few jobs (coding agent on two tool-call cases), so a tiny model could
  rank first for coding. The notes can now `withhold_roles` with a reason, shown in the
  profile; the exporter also scores saved replies again with the current job files.
- The sweep's tool script failed for config entries whose name differs from their file's
  name (Inferix tells loaded models apart by file name); the sweep now asks for `local`
  in that case (`stages/sweep.tool_script_model`).

## Check

`scripts/dev/verify.ps1`: format, clippy with warnings as errors, build and 612 tests pass.
The handlers are thin and are tested through the pure functions; the routes were also
tried against a running server (see below).

## Assumptions and risks

- The first export hashes every configured model file once (minutes for 50 GB); later
  exports reuse `hash-cache.json` in the results folder.
- `loaded` compares the config entry's file name with the loaded model's, so two entries
  that share one file both show as loaded.
- Results measured before manifests recorded checksums have none, so a re-uploaded file
  cannot be detected for them unless the notes list the checksum.
