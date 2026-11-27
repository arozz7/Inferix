# Phase 27 — Rename to Inferix, remove TurboQuant

**Status:** done. `scripts/dev/verify.ps1` passes (format, lint, build, 49
tests). A live test of `inferix serve` answered one OpenAI-style and one
Anthropic-style request and shut down cleanly.

## Why
The TurboQuant KV backend was a stub that was never enabled, so the old name
described nothing the server does.

## Changes
- Package, binary, CLI name, log messages, `owned_by` in `/v1/models` and the
  log file prefix are now `inferix`.
- Added brand assets in `docs/branding/`.
- Removed `src/kv_cache/turbo_quant.rs`, the `turbo-kv` feature, the `tq-kv`
  and `turboquant` dependencies, `BackendVariant::TurboQuant`, the `turbo3`
  argument and its test, `KvStrategy::TurboQuant`, and the TurboQuant target in
  `scripts/build-backend.ps1`.
- `scripts/build-backend.ps1` has no `-Target` parameter any more.

## Refactor mapping
- `cleanup_old_logs`: `src/main.rs` -> `src/log_files.rs` (with the new
  `LOG_PREFIX` and `is_own_log_file`).

## Tests added
- Log file matching covers current and legacy prefixes.
- KV cache type flags are always passed to `llama-server`.
- `config.example.toml` loads and has no unknown keys.
- Removed config values give an error naming the accepted value.

The tests were written alongside the code and were not seen failing first.

## Behaviour changes
- A config with `variant = "turbo_quant"` or `strategy = "turbo_quant"` is now
  rejected at startup. `llama_server` and `llama_native` still load.
- Old `turboquant.*.log` files are still removed by log retention.

## Unchanged on purpose
- Port 7432.
- External clients that use the provider name `turboquant`.
- Wording in earlier change logs and in the historical plan.

## Build setup
- Removed the pinned `linker = "link.exe"` from `.cargo/config.toml`. `rustc`
  now finds the MSVC linker itself.
- The README now states that log retention keeps conversation `*.jsonl` files.
  It said they were removed, which was never true.

## Known issue (existing before this phase)
A cold start that loads a large model from a hard disk can exceed the 180 s
`startup_timeout_secs`.
