# Phase 73: switching between entries that share a model file

## Problem
A request whose model name was contained in the loaded file's name was treated as already
loaded. With two entries on one GGUF (a base model and the same model with a LoRA), asking
for the base model while the LoRA one ran did not reload. The request was answered with the
LoRA still applied, under the base model's name.

## Change
`ModelRegistry::matches_current` now takes the `[[models]]` entries. The exact name of an
entry never counts as loaded by name alone, so the caller compares the settings that entry
would run: identical settings keep the running model, different ones reload it.

## Files modified
- `src/model/registry.rs`: the rule and its tests
- `src/server/gpu_host.rs`: both callers (chat gate, and taking the GPU back after media jobs)
- `src/server/model_availability.rs`: third caller
- `src/config/switch_tests.rs`: two entries on one file differ by their load flags

## Behaviour changes
- Asking for an entry by its exact name now loads that entry, even when its name is part of
  the running file's name. For example a plain `-30B` entry is no longer served by a running
  `-30B-Q8` variant.
- Short names, `local`, an empty name and file paths behave as before.

## Not changed
- While another reply is being generated, a switch is still held back and the loaded model
  answers.
- `/v1/models` still marks entries active by file, so entries that share a file are both
  shown as active.

## Risks
- A client that relied on an exact entry name being served by a variant will now see a
  reload (503 `model_loading`) on its first request.
