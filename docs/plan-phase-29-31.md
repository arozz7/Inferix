# Plan: model switching, per-model settings and native tool calls (phases 29-31)

Status: **approved 2026-11-28** with the recommended choices for D1 to D5.
Phases 29 (`aiChangeLog/phase-29.md`) and 30 (`aiChangeLog/phase-30.md`) are
implemented; phase 31 is not started. On 2026-11-28 the user chose to replace
tasks 30.3 and 30.4: `/v1/messages` is forwarded to llama-server's own Anthropic
endpoint instead of being translated to the OpenAI form. The tables below
describe the code as it was before phase 29.

## Why

Found by reading the code. Items 1-3 block Inkling 2 Mini and Flash-Next.
Items 4-8 affect coding agents on every model.

| # | Problem | Where |
|---|---------|-------|
| 1 | A model switch keeps the `[model]` vision projector, so every `[[models]]` entry gets it. `/v1/admin/load` does too. | `server/mod.rs`, `routes/admin.rs` |
| 2 | A switch starts from the *current* config, so earlier overrides pile up: `extra_flags` repeat; speculative decoding, sampling, context size and tensor split carry over. | `server/mod.rs` |
| 3 | The llama.cpp binary, ubatch size and KV type cannot be set per model. | `config/` |
| 4 | `tools` is not forwarded. It is rewritten as text in the system prompt, and calls are parsed back with Inferix's own parser. | `routes/openai.rs`, `routes/anthropic.rs` |
| 5 | Only `role` and text reach llama-server. Images, `tool_call_id` and prior `reasoning_content` are dropped, so `reasoning_preserve` has nothing to preserve. | `types/openai.rs`, `proxy.rs` |
| 6 | Non-streaming replies carry tool calls as raw text (OpenAI), or drop them and report `end_turn` (Anthropic). | `routes/` |
| 7 | `top_k` is forced to 20 when the client omits it. Inkling's recommended value is 0. | `routes/` |
| 8 | `request_timeout_secs` is defined but never read. | `config/server.rs` |

Evidence for fixing 4: sent directly to llama-server b12774, structured tool
calls passed for Qwen3.8-27B, Inkling 2 Mini and Qwen3.8-Flash-Next (read,
result, file write, streaming). These used two small tools, not a real agent
session. The change
logs for phases 15 and 23 record repeated repairs to the text parser.

## Decisions needed

| ID | Question | Recommendation | Cost of the other choice |
|----|----------|----------------|--------------------------|
| D1 | Per-model `binary_path`, or switch the global binary? | Per model. New models use the newer build now; the default model moves after a real agent session passes. | Global is one config line, but moves every model at once. |
| D2 | `request_timeout_secs`: enforce or remove? | Remove and document that there is no limit; a cold 128K prompt takes about 10 minutes. Existing configs that still have the line keep loading (unknown keys are ignored), and startup logs a warning to delete it. | Enforcing would start applying the `300` already in existing configs and cut off long reads unless the value is raised. It also needs cancellation tests. |
| D3 | Old text-based tool path | Replace it. Leave the unused parser in place until phase 31 passes, then ask before deleting. | A per-model switch keeps two paths to maintain. |
| D4 | Vision projector rule | A `[[models]]` entry gets a projector only if it names one (`mmproj_path`). The `[model]` file keeps its own. | "Inherit by default" needs a way to say "none" and repeats bug 1 when forgotten. |

D5, default setup: Qwen3.8-27B on both GPUs at 256K (recommended; the only
measured 256K setup at a usable speed, but it occupies the NVIDIA card), Qwen on
the large GPU alone at 128K, or Inkling 2 Mini at 128K (faster generation;
coding quality not compared).

D4 changes behavior: an existing entry that relies on the inherited projector
needs an `mmproj_path` line (done in task 29.7).

## Phase 29: model switching and per-model settings

Unit tests are written before each task's code.

| Task | Change | Tests first |
|------|--------|-------------|
| 29.1 | Move `build_args` to `server/llama_args.rs` (move only; `llama_process.rs` is at 578 lines). | Existing tests pass before and after. |
| 29.2 | Keep the startup config unchanged as a base. One function, `config/switch.rs`, applies a `ModelDefinition` to a copy of it. | `switching_twice_leaves_no_earlier_overrides`, `extra_flags_are_not_repeated` |
| 29.3 | Use that function for client switches and `/v1/admin/load`. | `admin_load_does_not_keep_previous_projector` |
| 29.4 | Per-model `mmproj_path` (rule D4). | `entry_without_projector_gets_none`, `entry_with_projector_uses_it`, `base_model_keeps_base_projector` |
| 29.5 | Typed `ubatch_size` in `[model]` and per model. | `ubatch_flag_appears_exactly_once`, `model_ubatch_replaces_base` |
| 29.6 | Per-model `binary_path` (D1), KV types and `top_k`; apply D2. | one override test per field |
| 29.7 | Update `config.example.toml` and README. Local config: remove `--ubatch-size` from `extra_flags`, add the projector line, add Inkling, correct Flash-Next. | `example_config_loads` still passes |

After 29.2 every switch starts from the base config, so a new entry inherits
`[backend]`'s Qwen settings. The Inkling entry must set its own:
`reasoning_effort = "high"` (its template default; it accepts `none`,
`minimal`, `low`, `medium`, `high`, `xhigh`, `max`), temperature 1.0,
top_p 1.0, top_k 0, min_p 0, ubatch 256, context 131072.

The Flash-Next entry (now the ISTA IQ3_XXS files; the earlier Q4 was deleted)
needs the newer build, all layers on the main GPU, no `tensor_split`,
`extra_flags` `--n-cpu-moe 27 --no-op-offload`, and 8 threads (16 and 28 read
prompts more slowly). Measured on Vulkan at 16K: about 97 tok/s reading and 18
generating. The SYCL build was no faster. Set
`reasoning_effort = "medium"` (the model's default is `xhigh`, which generates
more tokens). The prompt cache size must also be settable per model (add
`memory_budget_mb` to 29.6): free system RAM fell to about 23.5 GiB in the long
Q4 run, less than the 32 GB cache proposed for Qwen. The ISTA files left about
55 GiB free in the 16K test; a long run has not been measured. These were
measured text-only; adding its vision projector may need a higher
`--n-cpu-moe` to keep graphics memory spare.

**Qwen3.8-27B at 256K** measured well on both GPUs: context 262144, f16 KV,
`extra_flags` `--device Vulkan0,Vulkan1 --tensor-split 1,2.6 --fit off`, and
`[kv_cache] memory_budget_mb = 32768`. The default 8192 MiB prompt cache is too
small to hold a 128K or 256K conversation for this model, so returning to one
re-reads it. These settings use `extra_flags`, which today leak into later model
switches (bug 2), so 29.2 comes first for any setup that switches models.
With an empty `tensor_split` and `main_gpu` set, Inferix adds
`--split-mode none`, which limits the model to one GPU. A two-GPU setup must set
the typed `tensor_split = [1.0, 2.6]` (Inferix then sends `--tensor-split`) with
`main_gpu = -1`, and leave the split out of `extra_flags`. A load-only run with
`--n-gpu-layers -1 --tensor-split 1,2.6` and no `--main-gpu` gave the same
buffer layout on each GPU as the measured runs.

**Hardware settings must not be inherited (part of 29.6).** With Qwen as the
base `[model]`, other entries would otherwise run on two GPUs; Inkling was about
3.5 times slower that way. Add a typed per-model `devices` field (sent as
`--device`). `devices`, `tensor_split` and `main_gpu` come only from the model's
own entry, like the projector in D4. Tests first:
`single_gpu_entry_does_not_inherit_two_gpu_split`,
`two_gpu_entry_sends_devices_and_split_without_main_gpu`.

**Match the measured flags.** The speed tests passed `--fit off`,
`--device Vulkan1` and `-ngl 99`. Inferix passes `--n-gpu-layers -1`,
`--main-gpu 1` and `--split-mode none`, and leaves `--fit` at its default of
`on` (both builds), which may adjust values it treats as unset. Whether `-1`
counts as unset has not been checked. Add `--fit off` to the `extra_flags` of
the Inkling and Flash-Next entries.

Change log: `aiChangeLog/phase-29.md`.

## Phase 30: native tool calls and message pass-through

| Task | Change | Tests first |
|------|--------|-------------|
| 30.1 | OpenAI route: forward messages and `tools` as received; add only defaults the client omitted. | `tools_are_forwarded`, `images_and_reasoning_survive`, `client_sampling_wins`, `top_k_absent_unless_configured` |
| 30.2 | OpenAI replies: pass llama-server's `tool_calls` and `reasoning_content` through, streamed or not; keep metrics and conversation logging. | fixtures recorded from llama-server, both modes |
| 30.3 | Anthropic requests: map `tool_use`, `tool_result` and tools to the structured OpenAI form. | one test per block type |
| 30.4 | Anthropic replies: map tool calls and reasoning to `tool_use` and `thinking` blocks with `stop_reason: tool_use`. | `non_streaming_returns_tool_use`, `streaming_returns_tool_use` |
| 30.5 | Move translation code out of both route files so each drops below 600 lines. | tests pass before and after |

Upstream calls go through a trait, so route tests run against a mock with no GPU.

Change log: `aiChangeLog/phase-30.md`.

## Phase 31: verification through port 7432

1. `scripts/dev/verify.ps1` passes.
2. Add `scripts/deploy/smoke-tools.ps1`: tool call, tool result and file write
   on both routes, streamed and not.
3. Run it for each model. Confirm the spawn log shows the intended binary,
   ubatch size and projector. Check the llama-server log: all layers offloaded,
   GPU buffers on the intended card only, and the configured context per slot.
4. Switch between two models and back; confirm the flags match a fresh start.
5. Send one image to a model with a projector.
6. One real agent session per model before changing the default binary.

Change log: `aiChangeLog/phase-31.md`.

## Risks

- Tool parsing then depends on llama-server's template support. The configured
  older build has not been tested with structured tools; test it before 30.1,
  or move the default model to the newer build first.
- Agents that edit earlier history can force a full re-read on models with
  recurrent or sliding-window memory.
- Rollback: each phase is its own branch and pull request.
