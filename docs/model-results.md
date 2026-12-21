# Model comparison

Five local models, 30 November and 1 December 2026, on llama.cpp b12774 (Vulkan) with
an RTX 4070 Ti Super (16 GB) and an Arc Pro B70 (32 GB). How the tests work:
[testing.md](testing.md).

**This is the first round (November 2026).** Later results, with files, checksums and licences, are in [model-registry.md](model-registry.md), the techniques tried in [optimization-history.md](optimization-history.md), and the ranked advice in [what-to-use.md](what-to-use.md).

**Small samples.** One attempt per coding task and per prompt, two per game. Treat a
gap of a point or so as noise.

| Model (context) | Reply tok/s | Read tok/s near full | Codewords near full | Coding tasks (20 min limit) | Game, two tries /10 | Four prompts /40 |
|---|---|---|---|---|---|---|
| Qwen3.8-27B UD-Q6_K_M (256K) | 21.0 | 539 at 254K | 3/3 | 5/5 in 157 s* | 9.5, 9.5 | 39 |
| Inkling 2 Mini (128K) | 38.6 | 231 at 123K | 3/3 | 5/5 in 303 s | 8, 0 | 32 |
| Qwen3.8 Flash-Next (128K) | 12.2 | 87.5 at 123K | 3/3 | 5/5 in 750 s | 0, 0 | 26 |
| Granite 4.2 8B (128K) | 57.9 | 748 at 123K | inconclusive | 3/5 in 3311 s | 0, 0 | 19.1 |
| LFM3 1.7B (256K) | 118.9 | 1183 at 254K | 1/3 | 4/5 in 264 s | 0, 0 | 15.3 |

\* Coding tasks used the 128K drafting profile.

Reply and read speeds come from different context depths, as shown, so compare them
across rows with care.

## Four prompts

| Model | Debug | Unclear request | Edge cases | Refactor | Total | Reply minutes |
|---|---|---|---|---|---|---|
| Qwen3.8-27B | 10 | 10 | 10 | 9 | 39 | 19.8 |
| Inkling 2 Mini | 4 | 8 | 10 | 10 | 32 | 22.7 |
| Qwen3.8 Flash-Next | 1 | 6 | 10 | 9 | 26 | 25.1 |
| Granite 4.2 8B | 1 | 9 | 9.1 | 0 | 19.1 | 18.0 |
| LFM3 1.7B | 0 | 8 | 7.3 | 0 | 15.3 | 7.7 |

The parts graded by reading were scored by an AI assistant on copies with shuffled
names, except the refactor explanation point, which was read with names visible and
changed no score. Inkling wrote about twice as many reply tokens as Qwen (about 50,100
against 24,500), so Qwen finished sooner despite the lower speed.

## Recommendation

On these results: Qwen3.8-27B as the main coding model, Inkling 2 Mini second.

## Comparing later runs

The first sweep read a different long prompt from the one in `scripts/eval/`, which
now uses a fixed list of crates. Long-prompt read speed and recall from newer runs
start a new baseline.

---

## First-round notes (moved from the README, 2026-12-21)

The README's "Tested Models" section used to hold this November 2026 material (llama.cpp b12774, Vulkan, one run each, 27, 28 and 30 November). It is kept here as it was; the README now has the current setups.

Measured on the machine above with llama.cpp b12774 (Vulkan), one run each, on
27, 28 and 30 November 2026. "First request" is the first time a prompt of that
size is sent: reading it plus a short reply. Where a row says "read", the time is
for reading alone, because the reply ran long.

| Model | GPUs | Context | First request | Reply speed at that depth |
|-------|------|---------|------------|---------------------------|
| **Qwen3.8-27B** UD-Q6_K_M, f16 cache (the default then) | both | 256K | 256K tokens in 504 s | 10.6 tok/s |
| Qwen3.8-27B | both | 128K | 125K in 175 s | 14.1 tok/s |
| Qwen3.8-27B | B70 | 128K | 125K in 260 s | 13.7 tok/s |
| Inkling 2 Mini UD-Q4_K_XL, f16, `ubatch_size` 256 | B70 | 128K | 125K in 595 s | 24.9 tok/s |
| Inkling 2 Mini, q8_0, `ubatch_size` 128 | B70 | 256K | 256K in 62 min | 6.7 tok/s |
| Inkling 2 Mini UD-Q4_K_XL, f16, `ubatch_size` 256 (llama.cpp b12995, 10 December) | B70 | 192K | 189K in 705 s | 22.7 tok/s |
| Qwen3.8 Flash-Next GSQ-RCO IQ3_XXS, partly on the CPU | B70 | 128K | about 97 tok/s (16K prompt) | 17.8 tok/s (16K) |
| Granite 4.2 8B Q6_K, f16, `ubatch_size` 256 | both | 128K | 125K read in 168 s | 15.0 tok/s |
| Granite 4.2 8B Q6_K, f16, `ubatch_size` 256 | B70 | 128K | 125K read in 266 s | 13.5 tok/s |
| Granite 4.2 8B BF16, f16, `ubatch_size` 256 | both | 128K | 125K read in 249 s | 6.2 tok/s |
| Granite 4.2 8B Q6_K, q8_0, `ubatch_size` 256 | B70 | 256K | 256K read in 117 min | 1.9 tok/s |
| LFM3 1.7B BF16, f16, `ubatch_size` 512 | B70 | 256K | 256K read in 218 s | 45 tok/s |

- **Qwen3.8-27B** is the only setup here that read 256K in a usable time and
  recalled a codeword planted near the start of the prompt. It was checked
  through Inferix: tool calls on both APIs, an image, and the Pi agent. Only about
  2 GB stays free on the NVIDIA card, so avoid other GPU-heavy programs. On the
  B70 alone, a 256K request did not finish, even with a q8_0 cache; GPU memory
  most likely ran out.
- With a 32 GB prompt cache, returning to a 256K conversation after another
  request took 54 s. With llama-server's default of 8 GB, the whole prompt is read
  again.
- **Inkling 2 Mini** works well at 128K, and at 192K on the B70 alone: a 189K prompt
  took 705 s (nearly 12 minutes) to read, at 344 tok/s against 475 tok/s at 98K, and
  three of three planted facts were found. Replies after that use the cache. At `ubatch_size` 512 its reading speed
  collapsed after about 82K tokens. It needs a newer llama.cpp than b10488
  (tested with b12774). Its tool calls were checked with llama-server directly,
  not through the current Inferix routes.
- **Flash-Next** is too slow for long contexts on this machine; a 125K first read
  is estimated at 21 minutes or more and was not run.
- **Granite 4.2 8B** (Apache 2.0) is usable at 128K, its native window. With
  Q6_K it gave the codeword only when asked again: its first reply spent the
  test's 2,000-token limit on reasoning. BF16 gave it in the first reply but wrote
  at less than half the speed on the same two cards (cause not established).
  256K needs `--override-kv granite.context_length=int:262144`, was too slow to
  use, and its recall was not verified.
- **LFM3 1.7B** uses about 6.6 GB at its native 256K and is the fastest here. It
  gave the codeword for 16K and 32K prompts and missed it at 125K and 256K (a
  64K reply was cut off). Its model card does not recommend it for agentic coding,
  and the LFM Open License allows commercial use only below US$10 million in
  annual revenue.
- Granite Q6_K on the B70 and LFM3 passed the tool script through Inferix (both
  APIs, streamed and not) and two small file tasks in Pi.
- Coding tasks, prompts and a game were compared for five of these models on 30
  November and 1 December: see [docs/model-results.md](docs/model-results.md).

### The default setup

Set these in your copy of `config.example.toml`:

```toml
[model]
model_path   = "/path/to/Qwen3.8-27B-UD-Q6_K_M.gguf"
mmproj_path  = "/path/to/mmproj-F16.gguf"     # image input
devices      = ["Vulkan0", "Vulkan1"]
main_gpu     = -1
tensor_split = [1.0, 2.6]                     # in `devices` order
context_size = 262144
batch_size   = 8192
ubatch_size  = 512
threads      = 8

[kv_cache]
type_k           = "f16"
type_v           = "f16"
memory_budget_mb = 32768                      # prompt cache in system RAM

[backend]
chat_template_kwargs = { reasoning_effort = "medium" }
reasoning_preserve   = true
temperature          = 1.0
top_p                = 0.95
top_k                = 20
min_p                = 0.0
# --cors-origins localhost: llama-server otherwise accepts requests from any web page
extra_flags          = ["--flash-attn", "on", "--parallel", "1", "--fit", "off",
                        "--cors-origins", "localhost"]
```

Models can have their own settings in `[[models]]`, such as `devices` and
`ubatch_size`; see the [configuration reference](#configuration-reference).
Granite on the B70 alone, for example:

```toml
[[models]]
name         = "Granite-4.2-8B"
path         = "/path/to/granite-4.2-8b-Q6_K.gguf"
context_size = 131072
n_gpu_layers = -1
devices      = ["Vulkan1"]                    # the B70
ubatch_size  = 256

[models.load]
chat_template_kwargs = {}                     # replaces the Qwen value above
reasoning_preserve   = false
temperature          = 1.0
top_p                = 0.95
top_k                = 0
min_p                = 0.0
```

For both cards, use `devices = ["Vulkan0", "Vulkan1"]` and add
`tensor_split = [1.0, 2.6]` above `[models.load]`.

### Draft decoding on Qwen3.8-27B (November 2026)

Off in the tested setup, because it was slower here. A four-request test with
Qwen3.8-27B and a 64K prompt on the B70 took:

| llama.cpp | With MTP drafting | Without |
|-----------|-------------------|---------|
| b10488 | 1344 s | 719 s |
| b12774 | 423 s | 256 s |

Measure on your own hardware; `config.example.toml` shows the `spec_type`
settings.
