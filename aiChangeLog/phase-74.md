# Phase 74: a model that fails to start no longer blocks the one before it

## Problem
When `llama-server` did not become ready within `startup_timeout_secs`, the start returned an
error without waiting for the process to stop. It was only signalled when dropped. The previous
model was started straight away, found the port still taken, and the server was left with no
model.

## Change
A start that fails now stops the process and waits for it to exit before returning the error.

## Files modified
- `src/server/llama_process.rs`: `ready_or_stopped`, and a test with a stand-in backend that
  holds the port and never becomes ready.

## Risks
- A failed start can take longer to report: the wait for the process to exit is bounded at
  60 seconds.
