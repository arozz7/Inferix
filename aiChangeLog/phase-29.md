# Phase 29: model switching and per-model settings

Plan: `docs/plan-phase-29-31.md`, tasks 29.1 to 29.7.

## Files

| File | Change |
|------|--------|
| `src/server/llama_args.rs` | New. Holds the llama-server argument builder and its tests. |
| `src/config/switch.rs` | New. Builds a model's configuration from the startup configuration. |
| `src/config/switch_tests.rs` | New. Tests for the above. |
| `src/config/model.rs` | New per-model fields; `[model] devices` and `ubatch_size`. |
| `src/config/backend.rs` | `top_k`. |
| `src/config/server.rs` | `request_timeout_secs` removed (read only to warn). |
| `src/config/mod.rs` | `deprecation_warnings`, `same_settings`. |
| `src/server/mod.rs` | Keeps `base_config`; switching uses `apply_definition`. |
| `src/server/llama_process.rs` | Argument builder moved out; `kill` waits for exit. |
| `src/server/routes/admin.rs` | `/v1/admin/load` uses `apply_load_request`. |
| `src/server/routes/openai.rs`, `anthropic.rs` | Configured `top_k` is used. |
| `src/model/registry.rs` | Filesystem matches use default definitions. |
| `src/main.rs` | Logs a warning for removed settings. |
| `config.example.toml`, `README.md` | Document the new settings. |

## Moved code

- `build_args` and its tests: `server/llama_process.rs` -> `server/llama_args.rs`
  (move only; the 49 existing tests passed before and after).
- `apply_load_overrides`: `server/mod.rs` -> `config/switch.rs` (rewritten; it
  now also merges `top_k`).

## Behavior changes

- Every switch, including `/v1/admin/load`, starts from the startup
  configuration. Earlier overrides no longer pile up.
- `mmproj_path`, `devices`, `main_gpu` and `tensor_split` are inherited only by
  an entry whose path is the `[model] model_path` file.
- New per-model settings: `mmproj_path`, `devices`, `ubatch_size`,
  `binary_path`, `type_k`, `type_v`, `memory_budget_mb`, `top_k`.
- When `devices` or `ubatch_size` is set, the same flag in `extra_flags` is
  dropped with a warning.
- `/v1/admin/load` applies the first registry entry with the same path, then the
  request's context size and layer count.
- A client request naming the already loaded model by another name no longer
  reloads it.
- `request_timeout_secs` is gone. It was never enforced. Files that still have
  it load, with a warning.

## Fixed during end-to-end verification

- Model switches and `/v1/admin/load` failed with "port already in use": `kill`
  sent the signal and returned before the process had exited. It now waits (up
  to 60 s). Regression test: `kill_returns_only_after_the_port_is_free`.
- `/v1/admin/restart` never stopped the running process, so it always failed on
  the same port check. It now stops it first.

## Verification

`scripts/dev/verify.ps1` passed (74 tests). Through port 7432 with llama.cpp
b12774 on the development machine:

- Default model on two GPUs at 262144 context: a 256K first read took 504 s and
  found the planted detail; after an unrelated request, returning took 54 s with
  296 new prompt tokens.
- `/v1/admin/load` to two other models and back, `/v1/admin/restart`, and a
  client-requested switch and switch back (idle guard off in a copied config) all
  succeeded. The flags after switching back matched a fresh start.
- Streamed tool calls through the existing text-based tool path: three rounds of
  read, result and write passed on both the OpenAI and Anthropic routes, with
  two small tools and a short context.

## Known issues, not changed

- `/v1/admin/load` and `/v1/admin/restart` do not set the switching flag.
  Requests sent while they run fail instead of getting a retryable 503, and a
  client-requested switch could start at the same time.
- A switch or load that fails to start leaves no backend running.

## Assumptions and risks

- An entry for another file with no `devices` lets llama-server use every
  device, including an integrated GPU.
- `top_k` is still 20 when neither the request nor the config sets it; phase 30
  removes that default.
- Paths are compared as written: two spellings of one file (for example a link
  and its target) count as different files.
- `--device` was not tested with llama.cpp builds older than b12774.
