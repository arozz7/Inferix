# Phase 32: who may use the API

Requested by the user on 2026-11-28, after phase 31 showed that Inferix's port
accepted requests sent by other websites.

## Files

| File | Change |
|------|--------|
| `src/server/access.rs` | New. The rules, with no I/O. |
| `src/server/access_guard.rs` | New. Applies them to every request and serves with the sender's address. |
| `src/server/mod.rs` | The router is guarded; `serve` uses `serve_with_peers`. |
| `src/config/server.rs` | `api_key` (hidden when printed, never written out) and `allowed_origins`. |
| `src/config/mod.rs` | Exports `ApiKey`. |
| `src/main.rs` | Warns at startup when the network can connect but no key is set. |
| `src/server/access_tests.rs`, `access_guard_tests.rs`, `src/config/server_tests.rs` | Tests, written first. |
| `README.md`, `config.example.toml` | Describe the settings and use from another device. |

## Behavior changes

- A request whose `Origin` is not this machine's, or in `allowed_origins`, gets
  403. This includes `Origin: null`.
- A request that does not come over loopback must carry the key, as
  `Authorization: Bearer` or `x-api-key`; otherwise 401.
- With no `api_key`, such requests get 403. A setup that already listened on the
  network without a key stops accepting other devices until a key is set.
- Local requests are not asked for a key, and any key they send is ignored.
- Refused requests are logged with the sender, path and origin, never the key.
- Existing config files load unchanged.

## Verification

`scripts/dev/verify.ps1` passed (160 tests, 25 of them new). The new tests failed
against empty stand-ins first. `cargo check --features tui` passed.

Live on 28 November 2026: release build, llama-server b12774, Qwen3.8-27B, a copy
of `config.toml` with a test key and one listed origin, listening on 127.0.0.1.

- Refused with 403: chat posts as `text/plain` from another site and from `null`,
  and a messages post, a model list and a restart from another site. llama-server
  kept the same process.
- Accepted: no origin, a local page's origin, the listed origin and the
  placeholder `Bearer none`.
- The key appeared in no log and in none of `/health`, `/metrics` or the admin
  status and statistics replies.
- The phase 31 tool script passed 4/4, and two Pi 0.73.1 file tasks with
  `apiKey` `none` gave correct results.

Later the same day, listening on the network with a key set and a firewall rule
for TCP 7432 (private networks, local subnet):

- The health check, run by the user on a laptop with the key, worked.
- Sent to the server's own network address, `/health` without a key or with a
  wrong one got 401, and with the right one 200, both as `Authorization: Bearer`
  and as `x-api-key`. The refusals were logged with the sender; the key appeared
  in no log.
- `/health` over loopback still needed no key.

That evening the user ran Pi on the laptop. The server log shows:

- Two chat requests without the key refused with 401.
- With the key, two chat requests completed: the first ended in a tool call and
  the second in a reply, with no errors.

Not run from another device: refusal of another website's request, the
Anthropic route and a longer agent session. Those access rules are covered by
tests with a network address as the sender.

## Assumptions and risks

- The `Host` header is not checked. A page using DNS rebinding could still read
  `GET` replies such as `/health` and `/v1/models`, which browsers send without
  `Origin`.
- A proxy or tunnel on the same machine makes its requests look local.
- No limit on repeated wrong keys, and no encryption: for trusted networks only.
- No CORS headers are sent, as before.
