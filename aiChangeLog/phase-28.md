# Phase 28 — Prepare for a clean public repository

**Status:** published as a new public repository that starts from a single
commit, authored without an email address.

## Changes
- Replaced private project paths in tests and change logs with placeholders.
- Replaced machine-specific model paths with `C:/llama` examples.
- Replaced the agent-specific README section with generic client setup.
- Added `config.example.toml`; `config.toml` is now gitignored.
- Corrected the advice to use `config.local.toml`, which the server never read.
  Use `--config <file>` instead.
- Added the MIT `LICENSE` file named in `Cargo.toml`.
- Added `scripts/dev/verify.ps1` (format, lint, build, tests, file sizes).
- The CI workflow now runs only when started by hand.
- `scripts/build-backend.ps1` defaults to `C:/llama`; pass `-OutputDir` to use
  another folder.

## Risks
- `config.toml` is still tracked in the old history. The new repository must
  start from a fresh commit that leaves it out.
- `src/server/routes/openai.rs`, `src/server/stream_parser.rs` and
  `src/server/routes/anthropic.rs` exceed the 600-line soft limit.
