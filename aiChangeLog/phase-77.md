# Phase 77: strength of an add-on

## Changed
- `src/config/model.rs`: `[[models]]` add-on entries take an optional `adapter_scale`.
- `src/config/adapters.rs`: `Adapter` carries the strength (1.0 if unset). A value
  that is zero, negative or not a finite number makes the add-on unavailable.
- `src/server/adapter_request.rs`: a request that names the add-on applies it at that
  strength instead of a fixed 1.0.
- `config.example.toml`, `README.md`: document the setting.
- Tests in `adapters_tests.rs` and `adapter_request_tests.rs`.

## Behaviour
Entries without the setting behave as before.

## Assumptions and risks
Changing the value takes effect after a restart, like any config change.

## Live check
Muse Glimmer 1.5 Q8 with the publisher's rank-1 adapter at 1.1, drafter and projector
loaded. Stock answers, speed and draft acceptance were unchanged by loading it; through
both APIs the add-on matched llama-server at 1.1, which differed from 1.0 and 0.

