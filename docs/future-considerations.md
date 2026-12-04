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
