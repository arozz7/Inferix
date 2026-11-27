# Phase 25 — Wire up `--reasoning-preserve` as a config option

## Goal
Expose llama-server's `--reasoning-preserve` / `--no-reasoning-preserve`
flag as a proper TQL config option, and turn it on for Qwen3.8/Qwen3.6 —
per Unsloth's docs, hybrid-thinking Qwen models need this on to avoid
degrading ("sabotaging") their own reasoning across turns.

## Why
`llama-server --help` documents the flag: it "preserve[s] reasoning trace
in the full history, not just the last assistant message." Left unset (its
default, template-defined behavior), only the most recent turn's `<think>`
trace is kept when the conversation history is sent back to the model —
earlier turns' reasoning is dropped. For a hybrid-thinking model that's
meant to build on its own prior reasoning turn-over-turn, this forces it
to re-derive reasoning from scratch each turn instead, plausibly a
contributor to the reasoning-budget-exhaustion pattern investigated across
phases 20-24 (max_tokens spent entirely on `<think>` with no visible
output). TQL had no config surface for this flag at all — it wasn't in
`extra_flags`, so llama-server ran with its own default.

## Files Modified
| File | Change |
|------|--------|
| `src/config/backend.rs` | Added `BackendConfig::reasoning_preserve: Option<bool>` (global default; `None` leaves llama-server's own default in effect). |
| `src/config/model.rs` | Added matching `LoadConfig::reasoning_preserve: Option<bool>` for per-model overrides via `[models.load]`. |
| `src/server/mod.rs` | `apply_load_overrides` merges `load.reasoning_preserve` onto `config.backend.reasoning_preserve` when set, same pattern as the other typed override fields. |
| `src/server/llama_process.rs` | `build_args` emits `--reasoning-preserve` when `Some(true)`, `--no-reasoning-preserve` when `Some(false)`, and nothing when `None`. 3 new unit tests covering all three states. |
| `config.toml` | Set `reasoning_preserve = true` under `[backend]` (Qwen3.8, the active default model) and under both Qwen3.6 `[[models]].load` entries (same hybrid-thinking family), with a comment explaining why. Left DeepSeek-V4-Flash's entry untouched — different architecture, not confirmed to need or support this flag. |

## Behavior Changes
- llama-server is now launched with `--reasoning-preserve` for all
  Qwen3.6/3.8 configs, so it retains every turn's reasoning trace in the
  history sent back to the model, not just the last one's.
- No effect on any model whose config doesn't set `reasoning_preserve`
  (defaults to `None` → llama-server's own default, unchanged from before
  this phase).

## Assumptions & Risks
- Preserving full reasoning history in every subsequent prompt increases
  prompt-token count per turn (more `<think>` content resent each time) —
  a direct tradeoff against the context-growth concerns raised in earlier
  phases. Worth watching `/health`'s context percentiles after deployment
  to see the actual size of that increase in practice.
- Not yet deployed — same file-lock-on-restart constraint as prior phases.
