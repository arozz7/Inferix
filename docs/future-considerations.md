# Future considerations

Ideas that are different from what Inferix does today. None is planned or approved. Each
needs its own plan and the user's decision before any work starts.

## Basalt (found 2026-12-04, not used)

Source: <https://github.com/jesdga95/basalt> (MIT, C++, release 0.6.2 of 2026-12-02).
Read from its README, platform notes and release notes. Not installed or tried.

**What it is:** a local inference engine, separate from llama.cpp, with OpenAI- and
Anthropic-compatible servers. It runs a fixed list of models (Qwen3.8-Flash-Next,
Qwen3.8-27B, Qwen3.6-35B-A3B, Inkling 2 Mini, DeepSeek-V4.1-Flash, Hy4-flash,
ERNIE-5.5-Flash, Gemma 4, GLM-5.3-Flash) in its own `.basalt` format, converted from the
original checkpoints.

**Why it cannot run here:**

- It needs an NVIDIA Blackwell card (compute capability 12.0) and CUDA 13. This PC has an
  Ada card (RTX 4070 Ti Super) and an Intel card (Arc Pro B70).
- An Ada card works only as a second card that holds experts, in a special build, and a
  Blackwell main card is still required.
- It does not read GGUF, so no current model file would load.

**Ideas worth keeping:**

| Idea | What it is | Where it could matter |
|------|------------|-----------------------|
| Experts in system RAM | mixture-of-experts layers that do not fit in video memory are computed on the CPU | very large MoE models; llama.cpp has its own flags for this (`-ot`, as Qwen4 uses) |
| Drafter shipped with each model | a matching small model for faster decoding, on by default | our drafting tests (Qwen draft length) |
| Conversation cache on disk | keeps the KV cache of earlier turns across requests and restarts | long agent sessions, where re-reading a 150K prompt costs minutes |
| Multi-GPU modes named by the user | `peer`, `split` or `tensor`, with refusal and a reason when a mode cannot run | our `tensor_split` and the NVIDIA slowdown notes |
| Parallel slots decoding together | several requests share one pass through the weights | several agents at once; we run one slot |

**If a second backend is ever wanted:** Inferix proxies one `llama-server`. Basalt could be
proxied the same way, but only on a Blackwell machine. That is a separate phase and would
need its own plan.

## Characters, animation and what local-upscale teaches (found 2026-12-19, nothing tried)

Read from the projects' public pages and READMEs only. None is installed. Claims are the
authors' own, and numbers come from their machines.

### Character and animation pieces

| Project | Licence | What it is | Where it could fit |
|---------|---------|------------|--------------------|
| humanoit (`azakhary/humanoit`) | MIT code; third-party assets have own terms | Browser 3D character editor: body, face, strand hair, clothes with cloth simulation; exports rigged GLB. Needs Node 22.12+ and a local helper process | A rigged-human partner to TRELLIS.2 props. Use as an external tool; do not copy its code |
| GNM (`google/GNM`) | Apache-2.0 | Parametric 3D head model, plus a suite that fits a head mesh to a photo or video. Python 3.12+; CPU rendering by default, CUDA optional; weights through Kaggle, size not stated | A "photo to 3D head" endpoint feeding characters |
| kimodo-qwen-adapter (`ubaada/kimodo-qwen-adapter`) | Apache-2.0 (Kimodo's own licence not checked) | A 67 MB adapter that swaps the text encoder of NVIDIA's Kimodo text-to-motion model for Qwen3-Embedding-0.6B; about 2.4 GB of VRAM instead of about 17 GB. Exports a GLB animation retargeted onto a rigged character | "Text to animation clip" for rigged characters. First check Kimodo's licence |
| NVIDIA Warp (`NVIDIA/warp`) | Apache-2.0 | Python kernels compiled for CPU or CUDA: physics, geometry, differentiable simulation | Mesh and collision checks for the "3D check and retry" idea; not an LLM tool |

Ideas from humanoit worth keeping: a thin browser UI with a separate local helper that does
installs and heavy native work; an explicit approval step before the browser connects to
the helper; a package catalog file that drives downloads; an MCP layer so an assistant can
drive the editor.

An idea from the Kimodo adapter: replace a large frozen conditioning encoder with a small
trained adapter and leave the main model untouched. Its author found that 4-bit weight-only
quantisation holds up across diffusion steps while 8-bit activations compound errors.

### Lessons from local-upscale (`HerRei/local-upscale`, LocalSR)

A desktop app for photo and video upscaling. Docs read: models, platforms, benchmark, video
support, architecture (model speeds, steps, engine file lists), five decision records, the
2026-11-23 postmortem, testing, model licences and known limitations. Reused ideas, most
useful first:

1. **Run each model in its own worker process** and talk to it with JSON lines over stdio.
   Killing the worker is the only reliable way to give GPU memory back, and the host
   survives out-of-memory crashes.
2. **Check outputs, not only launches.** Operators can silently fall back to the CPU, and
   some models give blank or garbled output on one backend (the same problem as Glimmer's
   vision on Vulkan). A parity check of GPU output against a CPU reference per model and
   backend, with a fallback, would catch it.
3. **Refuse a broken result instead of saving it.** On unstable output it retries on a
   wider crop, then mirrored, then rotated; if all fail it writes nothing. It also refuses
   jobs whose estimated memory is over about 70% of RAM before starting.
4. **Learn seconds per unit of work from finished jobs.** Use the lower middle of the newest
   five runs; fall back to a benchmark, then to a ratio against a reference model; never
   estimate across backends.
5. **Rights as data.** Each catalog entry carries a rights status; automatic choice skips
   unresolved and non-commercial entries; user pins survive catalog updates. Entries are
   listed only with an exact source, hash, load test and recorded licence.
6. **Check every file against a signed list** (path, size, hash) at install and at every
   start; load only safetensors or GGUF; pin upstream revisions.
7. **Test upgrades from older releases.** A postmortem found that changing a manifest in
   place broke every installed older updater, because no test ran an old updater against
   the new release.
8. **Name the hardware on every number**, version the benchmark workload, and say plainly
   which numbers are one run on one machine.

Not copied from it: its model catalog (we already have our own registry), its preview
transport, and its desktop UI.
