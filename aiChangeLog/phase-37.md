# Phase 37: a failed model switch no longer leaves Inferix empty

Plan agreed in chat 2026-12-10 (three files, no new settings).

## Problem

On 2026-12-09 a client-triggered switch from Qwen4 to Inkling failed: llama-server exited
about 20 ms after launch with no output. The old process had already been killed and
marked *stopped* (not *crashed*), so the watchdog never restarted anything. Reloading
Qwen4 failed the same way, and every request failed until Inferix was restarted by hand.
A repeat on a fresh Inferix (laptop idle) switched both ways in 42 s and 46 s, so the
cause of the instant exit is still unknown.

## Files

| File | Change |
|------|--------|
| `src/server/model_swap.rs`, `model_swap_tests.rs` | new: `start_or_restore` starts the new model and, if that fails, the previous one |
| `src/server/mod.rs` | new `AppState::swap_model` (kill, set config, `start_or_restore`, put state back); the request-triggered switch uses it |
| `src/server/routes/admin.rs` | `/v1/admin/load` uses `swap_model`; its error text now includes the whole error chain |
| `src/server/llama_process.rs` | `start` builds on `start_with(attempts, delay)`; logs and returns the exit status when the child exits during startup; launches again (3 attempts, 5 s apart) only if it exited within 5 s of launch |

## Behaviour changes

- A failed switch starts the previous model again. The switch still reports an error
  (admin load answers 500 with the reason, plus "the previous model was started again").
- If both fail, the error names both reasons, and the config goes back to the previous
  model.
- A process that dies within 5 s of launch is launched again up to 3 times. A process that
  loads for a while and then exits (a bad model or option) is not retried.
- The log now shows `llama-server exited during startup` with the exit status.

## Tests

`model_swap_tests.rs` (new model starts; new fails and old comes back; both fail) and two
tests in `llama_process.rs` (an instant-exit program is launched again and its exit code
reported; a missing binary is not retried).

## Assumptions and risks

- The cause of the instant exit is not known. The retry may not help if it comes from the
  machine state (for example memory or handles) and not from timing; the exit status in
  the log should show it next time.
- The previous model is restored with its own config; if a switch fails after a long
  agent run, the previous model's loaded prompt cache is gone.
- Not yet tested on the live setup: forcing a failed switch to watch the restore.

## Part 2: switching while an agent is working (2026-12-10)

An agent sends a request every few seconds, so the 30 minute quiet period could never pass
and a client that picked another model (Pi, Qwen4 to Inkling) was answered by the loaded
model without any sign. Decision: switch as long as no reply is being generated.

| File | Change |
|------|--------|
| `src/server/model_swap.rs` | new `may_switch(active_replies, since_last_request, idle_timeout_secs)`; a reply in progress always blocks, the quiet period is optional |
| `src/server/mod.rs` | `trigger_model_switch` uses `may_switch` with `metrics.active_requests`; the log line is now "model switch held back" with the reason |
| `src/config/model.rs` | doc comment of `model_idle_timeout_secs`: `0` means switch as soon as no reply is being generated |
| `config.toml` (not in git) | `model_idle_timeout_secs = 0` |

Behaviour change: with `0`, a request for another registered model name reloads that
model at the next gap between replies, about 45 to 80 s (clients get 503 while it loads).
Any client that sends another model name now causes that; the default stays 1800.
Risk: `active_requests` is counted when the reply stream starts, so a request that arrives
in the same instant as a switch is not counted.
