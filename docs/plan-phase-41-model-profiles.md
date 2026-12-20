# Plan: model profiles endpoint (phase 41)

Status: **approved 2026-12-19** with the four decisions below. Phases A and B are built and
tried against a running server (see `aiChangeLog/phase-41.md`).

## Goal

An app or agent can ask Inferix which loaded-or-loadable model suits a task, what it
costs to use it, and with which settings, from measured results rather than from
guesses. Inferix only serves data that the test harness produced, and it says when the
data is thin, old or no longer matches the file on disk.

## Design

**Data flow.** The harness writes a versioned `model-profiles.json`; Inferix reads it and
serves it. Nobody edits the JSON by hand. Hand-written facts (caveats, licence flags,
recommended settings, the task vocabulary) live in a small curated file,
`scripts/eval/model-notes.toml`, and the exporter merges the two.

```text
results folders ──┐
(sweep, jobs,     ├─> jobs export ──> model-profiles.json ──> Inferix ──> GET /v1/models/...
 registry sha256) │        ▲
model-notes.toml ─┘        └ checks the files still match Hugging Face (upstream.py)
```

**Profile (schema 1), one entry per model**

| Field | Contents |
|---|---|
| `name`, `files` | model name in the config; file names with size and sha256 |
| `measured` | date, llama.cpp build, backend (Vulkan, CUDA + Vulkan), context size tested |
| `speed` | reply tok/s (short, 98K, 188K), reading tok/s (8K, 98K, 188K), load seconds |
| `memory` | GiB on each device and in system RAM |
| `jobs` | per job: batch A and B pass counts, sample sizes, verdict (good, weak, unsettled, incomplete), median tokens and seconds per attempt |
| `roles` | `fit`, `not_fit`, `untested`: a role is fit only when all its jobs are good |
| `settings` | context, devices, ubatch, sampling, reasoning effort per task kind |
| `caveats` | free text from the notes file (a required build, vision limits, licence conditions) |
| `status` | `current`, `stale` (file size differs from the profile) or `untested` |

No file paths, machine names or keys appear in the data.

**Endpoints** (same API key and CORS rules as the other `/v1` routes)

- `GET /v1/models/profiles`: the raw profiles; `?model=NAME` for one.
- `GET /v1/models/recommend?task=code-review&context=128000&max_load_s=90&prefer=speed`:
  ranked candidates with a reason for each. The task words map to roles through a table
  in the data file, so apps and the harness share one vocabulary. Ranking: only models
  that are in the config and not `stale` or `untested` for the task; verdict first, then
  fits the context asked, then speed or token cost (`prefer`), and it adds the cost of
  switching from the model that is loaded now (load time, and that switching evicts it).
- No profile file configured: both return `{"configured": false}` with status 200, so
  an app can tell "no data" from an error.

**Not in this phase:** media models (image, 3D, speech); `/v1/admin/load` stays as it is
(a client calls it after choosing); automatic switching by Inferix.

## Phases and tasks

Tests are written before the code. Each phase updates `aiChangeLog/phase-41.md`.

### Phase A: export from the harness (Python, `scripts/eval/`)

1. Schema module `common/profiles.py`: dataclasses and validation, schema version.
   Tests: a valid profile round-trips; unknown fields, missing sha256 or a bad verdict
   are rejected.
2. Collectors: speed from a sweep's `results.jsonl`, jobs from `common/jobs.tally` and
   `effort`, memory from the sweep's memory rows, build from `manifest.json`.
   Tests: fixture results folders give the expected numbers; a missing stage gives
   `untested`, not zero.
3. Notes file `model-notes.toml` and its loader. Tests: unknown model names in the notes
   are an error; caveats are text only.
4. `jobs export --results A B ... --out FILE` merging the above; refuses to write when a
   model's recorded sha256 differs from the file being described unless `--allow-stale`.
   Tests: output validates against the schema and contains no path or `api_key`.
5. Docs: a section in `docs/testing.md`; an example file in `docs/` (two models, made
   up) used by both the Python and Rust tests.

### Phase B: serve it (Rust, `src/`)

1. `config/profiles.rs`: optional `[profiles] file = "..."`; default none. Tests: absent
   table, relative path, missing file (a clear startup error, not a panic).
2. `server/profiles/` (types, load, validate, staleness): serde types matching the
   schema; a size check of each model's file against the profile; `unwrap_used` stays
   denied. Tests: the shared example file loads; a wrong schema version is refused; a
   changed size marks the model `stale`.
3. `server/profiles/recommend.rs`: a pure ranking function. Tests: role filter, context
   filter, `stale` and `untested` excluded, `prefer=speed` against `prefer=tokens`,
   tie order, switch cost added only when another model is loaded, empty result explained.
4. `server/routes/profiles.rs` with the two routes and state wiring. Tests: auth
   required, `{"configured": false}` when absent, unknown `task` returns 400 with the
   list of known tasks, `?model=` unknown returns 404.
5. README section "Choosing a model", the example response, and the config sample.

### Phase C: checks

`scripts/dev/verify.ps1` (format, clippy with warnings as errors, build, tests, file
sizes); file sizes kept under 600 lines; a staged-diff scan for keys, paths and machine
names before any commit.

## Decisions (made 2026-12-19)

1. **The profile file lives next to `config.toml`,** not in the repository. The example
   in `docs/` is made up. The curated notes file is local too
   (`scripts/eval/model-notes.local.toml`, ignored by git, with a committed
   `model-notes.example.toml`), like `settings.local.toml`.
2. **Staleness is the file size at server start.** The full sha256 stays in the
   exporter, because hashing a 50 GB file takes minutes.
3. **Both** the ranking and the raw data are served.
4. **`rules-only`:** the story-writer role is marked `rules-only` in the exporter until a
   blind reading grade is recorded for that model in the notes file.

## Risks

- Small samples (two or three attempts, one or two cases per batch) can look more certain
  than they are; every verdict ships with its counts, and `unsettled` is a first-class
  state.
- Results age: a new llama.cpp build or a re-uploaded file changes speed and quality.
  Each profile shows its date, build and file size, and `stale` is computed, not claimed.
- Our role definitions are ours. The task table lives in the data, so changing it needs
  no server release.
- A client may flip models per request; load times are 13 to 200 seconds. The ranking
  reports switch cost so a client can stay on one model.
