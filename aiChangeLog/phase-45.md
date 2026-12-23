# Phase 45: startup preference list with fallback

## What changed
- `[model] default_models`: names from `[[models]]`, best first. Startup loads the first entry whose
  files are all present and starts. `default_model` (until now parsed but unused) counts as a list
  of one. Without either, startup is unchanged.
- Availability is checked before launch: model (all parts of a split model), drafter, vision
  projector, `llama-server` program. A launch that fails moves on to the next entry too. When
  nothing starts, Inferix stops with every reason listed.
- `GET /health`: new `startup` block (`wanted`, `loaded`, `fell_back`, `skipped`).
- `GET /v1/models`: `available` on every entry, and `unavailable_reason` when false.
- `X-Inferix-Fallback` header on `/v1/` replies while a later choice runs.
- A request that names an unavailable model gets 404 with the reason and the available models,
  instead of being served by the loaded model.
- Reasons name files, never folders, so they can be sent to clients.

## Files
| File | Change |
|---|---|
| `src/config/startup.rs`, `startup_tests.rs` | New: preference list, file checks, plan, report, header text; 10 tests |
| `src/config/model.rs`, `mod.rs` | `default_models` field; exports |
| `src/server/startup_launch.rs` | New: first candidate that starts, records launch failures; 5 tests |
| `src/server/model_availability.rs` | New: unavailable message, fallback header layer |
| `src/server/mod.rs` | `AppState.startup`; startup through the plan; header layer |
| `src/server/routes/{openai,anthropic,models,metrics}.rs` | 404 for an unavailable model; `available` fields; `startup` in `/health` |
| `README.md`, `config.example.toml` | Documentation |

## Assumptions and risks
- Availability only tests that files exist; a corrupt file still fails at launch, and the launch
  failure then moves on to the next entry.
- With a preference list, a failed first launch costs its startup time (and its retries) before
  the next entry starts.
- The routes' glue (`/health`, `/v1/models`, header, 404) is checked against the running server,
  not by unit tests: building an `AppState` needs a real process.
