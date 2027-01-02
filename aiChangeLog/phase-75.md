# Phase 75: switch an add-on (LoRA) on and off without a reload

## Why
A model and its LoRA version were two entries loading the same file, so going from
one to the other reloaded the model. llama-server can set a LoRA's strength per
request; measured on the pinned build, strength 0 gave the same answers and writing
speed as the model without the LoRA.

## Changes
- `[[models]]` entries may name a `base` entry and an `adapter` file. Both names run
  with the base's settings; the LoRA is loaded switched off (`--lora-init-without-apply`).
- Every chat and messages request to a model with add-ons carries its strength. Only
  the add-on's exact name turns it on; a client's own `lora` value is overwritten.
- Logs name the add-on for requests that used it.
- A badly written add-on entry is listed as unavailable with the reason. A missing
  LoRA file makes only the add-on unavailable; the base still runs.
- `/v1/admin/load` by path uses the base entry.

## Files
- New: `src/config/adapters.rs`, `src/config/adapters_tests.rs`,
  `src/server/adapter_request.rs`, `src/server/adapter_request_tests.rs`
- Changed: `src/config/{mod,model,switch,startup}.rs`, `src/server/{mod,llama_args,llama_process,model_availability}.rs`, `src/model/registry.rs`,
  `src/server/routes/{openai,anthropic,profiles}.rs`, `config.example.toml`, `README.md`

## Assumptions and risks
- A partial name (`cyb`) still finds the add-on entry but does not switch it on.
- Entries that add a LoRA through `extra_flags` keep working as before.
- llama-server applies a LoRA to any request that does not mention it, even with
  `--lora-init-without-apply`, so Inferix sets every add-on to 0 after each start. A
  start where that fails counts as a failed start.
- Builds on the phase 74 fix (failed starts stop the process).
