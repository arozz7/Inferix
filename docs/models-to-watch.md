# Models to watch

Specialized open models that may be useful for agents later. None of these has been
downloaded, loaded in Inferix or benchmarked. Facts come from the sources linked in each
entry, read on the date shown. Check the model card again before using one.

Add an entry when a model is worth remembering. Move it to
[`model-results.md`](model-results.md) once it has been run through the
[test suite](testing.md).

## Granite Docling V2 (IBM, 2026-11-30)

Reads page images (scans, PDFs) and writes structured documents: headings, tables,
formulas, code blocks, pictures and reading order. Output is DocLang, which the Docling
library turns into Markdown, HTML or JSON. A caller can ask for part of a page, such as
only the tables.

| Model | Hugging Face | Listed size | Note |
|-------|--------------|-------------|------|
| Granite Docling V2 2B | [ibm-granite/granite-docling-v2-2b](https://huggingface.co/ibm-granite/granite-docling-v2-2b) | 3B on the listing | most accurate, per IBM |
| Granite Docling V2 500M | [ibm-granite/granite-docling-v2-500m](https://huggingface.co/ibm-granite/granite-docling-v2-500m) | 0.6B on the listing | built for speed, 18.49 pages/s on one H100, per IBM |

- **Licence:** Apache 2.0.
- **Runs with:** Hugging Face Transformers, vLLM, MLX-VLM, Docling. The announcement does
  not mention GGUF or llama.cpp.
- **Not stated:** context length and base model.
- **Benchmarks:** IBM scored them itself and two test sets are internal, so the numbers
  cannot be compared with public leaderboards.
- **Flash variants** (2B and 500M) exist only in IBM's paid watsonx service.
- **Replaces** `ibm-granite/granite-docling-258M`.
- **Possible use:** a document-reading tool for an agent, such as turning a PDF into
  Markdown before the coding model sees it.
- **Inferix cannot serve it.** Inferix runs GGUF models through `llama-server`. Neither V2
  repo has a GGUF, official or community (checked 2026-12-01). The older
  `granite-docling-258M` has GGUFs (`ibm-granite/granite-docling-258M-GGUF`,
  `ggml-org/granite-docling-258M-GGUF`). Not run through Inferix yet: that needs a
  `[[models]]` entry in `config.toml`.
- **Measured in WSL on the RTX 4070 Ti Super** (2026-12-01, Transformers, bf16, one page
  at a time, prompt `<doclang>`; five generated pages from `scripts/lab/make_pages.py`:
  table, formula, code, two columns, poor scan). Both models read all five pages with the
  right text and reading order. The 500M turned `*` into `∗` on the formula page, which
  the text-match check counted as a miss; the 2B kept `*`. The 2B read the table into
  header and body cells. Small clean pages only: a smoke test, not an accuracy result.

  | Model | Seconds per page | Peak GPU memory | Load |
  |-------|------------------|-----------------|------|
  | 500M | 1.0 to 1.8 | 1.2 GB | 2 s (14 s the first time) |
  | 2B | 1.0 to 1.8 | 4.4 GB | 77 s the first time |

- **WSL notes:** PyTorch with CUDA 13 (the default `pip` build) crashed with a
  segmentation fault on the first GPU call; the CUDA 12.8 build (`--index-url
  https://download.pytorch.org/whl/cu128`) works, with `PYTORCH_NVML_BASED_CUDA_CHECK=0`.
  The Ubuntu has a stale NVIDIA 580 driver library in `/lib/x86_64-linux-gnu`, which
  is probably why; it was left alone.

Sources: [The Next Web](https://thenextweb.com/news/ibm-granite-docling-v2-open-document-conversion-models),
[IBM's Hugging Face post](https://huggingface.co/blog/ibm-granite/granite-docling-v2-compact-vision-language-models).
The Reddit thread that prompted this entry could not be read.

## Qwen4-35B-A3B (Qwen, found 2026-12-04): candidate to test

A 35B mixture-of-experts model with 3B active parameters, built for agentic coding and
vision (text, images and video). Not a specialist like Docling: it is a possible main
agent model, so it should go through the [test suite](testing.md).

- **Hugging Face:** [Qwen/Qwen4-35B-A3B](https://huggingface.co/Qwen/Qwen4-35B-A3B) and
  [unsloth/Qwen4-35B-A3B-GGUF](https://huggingface.co/unsloth/Qwen4-35B-A3B-GGUF) (not
  gated; 61 files; updated 2026-12-04). Licence tag: Apache 2.0.
- **Context:** native 1,048,576 tokens (1M), so 128K and 256K are well inside it.
- **Layout (per Qwen's card, as quoted by Unsloth):** 40 layers, three Gated DeltaNet
  linear-attention layers for each sparse-attention layer, 256 experts (8 routed and
  1 shared active), plus a 20B n-gram "engram" table and a 2B multi-token-prediction head.
  Every Unsloth GGUF includes the prediction head.
- **Vision:** projector files `mmproj-F16.gguf`, `mmproj-BF16.gguf`, `mmproj-F32.gguf`
  in the same repo; `mmproj_path` in Inferix would point at one.
- **Thinking:** hybrid. Efforts `xhigh`, `high` (default), `low`, `off`; `--reasoning off`
  in llama.cpp. Recommended settings, thinking: temperature 1.0, top_p 0.95, top_k 20,
  min_p 0. Non-thinking: temperature 0.7, top_p 0.8, top_k 20, presence penalty 1.5.
- **Quants that fit our cards** (Unsloth's figures; accuracy is their own score against the
  BF16 model; 16 GB + 32 GB = 48 GB across the two cards):

  | Quant | Download | Accuracy vs BF16 (95.3%) | Note |
  |-------|----------|--------------------------|------|
  | UD-IQ4_XS | 32.0 GB | 95.2% | smallest with almost no loss |
  | UD-Q4_K_XL | 36.2 GB | 95.0% | their suggested start |
  | UD-Q5_K_M | 42.4 GB | 95.2% | tight with 256K of cache |
  | UD-Q6_K | 50.9 GB | 95.3% | does not fit both cards with context |

  Below 3-bit the page warns about loops. The engram table (11.5 to 21.8 GB depending on
  the quant) can sit on disk or in RAM, so the weights on the GPUs are smaller than the
  download. Unsloth's page contradicts itself on that ("20GB engram on SSD" against an
  11.5 GB table), so the real memory use has to be measured.
- **Needs a newer llama.cpp.** Support is in llama.cpp pull request #33626 ("model:
  qwen4"), merged 2026-12-03. Our live build is b12774, which is older, so it cannot load
  this model. The newest release at the time of checking was b12973. An upgrade means the
  usual re-check on both cards, since the earlier b12774 move needed benchmarks.
- **Flags from Unsloth:** `--load-mode mmap --lazy-mode on -ot per_layer_token_embd=CPU`,
  and for drafting `--spec-type draft-mtp --spec-draft-n-max 2` (they quote 1.3x faster
  decoding). Check each flag against the new build's `--help` before relying on it.
- **Tool calling and long context (Unsloth's tests):** the 8-bit quant scores 0.870 on
  BFCL v3; only the 1-bit quant is clearly lower. Most quants score 0.98 to 1.00 on a
  recall test at 128K.
- **Not verified:** Qwen's benchmark claims (DeepSWE 61.8, Terminal-Bench 4.1 21.2) are
  self-reported.
- **Set up here (2026-12-04):** UD-Q6_K (two shards, 29.2 and 21.8 GB) and `mmproj-F16.gguf`
  are in the local models folder under `unsloth/Qwen4-35B-A3B-GGUF`. llama.cpp b12973
  (Vulkan) is unpacked next to the b12774 build.
  A CPU-only run of b12973 loaded the model in 5 s (lazy loading) and answered a short
  prompt with its reasoning, 7.5 tok/s on the CPU. A `[[models]]` entry
  `Qwen4-35B-A3B-UD-Q6_K` is in `config.toml` (two cards, 256K context), but `[backend]`
  `binary_path` is still b12774, so it will not load until that moves.
- **Measured on both cards (2026-12-04, llama.cpp b12973, one run each, 256K context,
  f16 cache, ubatch 512, drafting off, no Inferix in between):** the sweep's prompts and
  corpus, run by a short script, not through the sweep command. It loaded in 40 s.

  | Check | Result |
  |-------|--------|
  | Short replies (6 prompts) | 68.5 to 69.1 tok/s, median 68.95 |
  | 131K prompt | read in 122 s (1165 tok/s); 3 of 3 codewords; decode 48 tok/s |
  | 254K prompt | read in 283 s (924 tok/s); 3 of 3 codewords; decode 43 tok/s |
  | Follow-up question | correct, answered from the cache in 3 s |
  | GPU memory | 12.8 GiB on the RTX 4070 Ti Super and 24.2 GiB on the B70 at 254K |

  For comparison, `config.toml` records Qwen3.8-27B at 784 tok/s read at 128K and 537 at
  256K on b12774. Different build and model, so not a controlled comparison. Not yet run:
  The vision check was not run.
- **Test suite through Inferix (2026-12-04, b12973 from a copy of the config, one run each,
  default high thinking):**

  | Test | Result |
  |------|--------|
  | Sweep | short replies median 68.7 tok/s; 131K read at 1330 tok/s and 254K at 923 tok/s (decode 42.9), 3 of 3 codewords at both; follow-up correct; tool script 4 of 4; both Pi file tasks correct |
  | Coding tasks | 5 of 5 after reading each diff and running the checks; contamination check clean |
  | Debug prompt | 1 of 10: blamed `splitlines()` and `errors="ignore"`, never named the ANSI colour codes; its fix fails on coloured lines |
  | Unclear-request prompt | 10 of 10 |
  | Edge-cases prompt | 0 of 10: all 32,768 tokens went to reasoning (523 s) and the reply was empty |
  | Refactor prompt | about 5 of 10: compiles, 10 existing tests pass, clippy clean, no long function; the result differed from the original on 64 of 600,044 inputs |
  | Game, seeds 1 and 2 | about 8.5 and 8 of 10, no console errors. Not played by hand; the check does not fight enemies. Seed 2: `R` does nothing on the game-over screen (the code tests a mode that is never set) |

  The replies were graded by name, not as shuffled copies. A reading of single runs.
  Not tried: a lower thinking effort, which might fix the empty edge-cases reply.
- **Next:** the user decides whether to move `[backend] binary_path` to b12973. Qwen3.8 and
  Inkling both load and run on it (see the side-by-side below).

- **Side by side on one build (2026-12-04, all three on llama.cpp b12973 from the same
  config copy, no drafting, one run each):** Qwen3.8-27B at 256K, Inkling 2 Mini at 128K,
  Qwen4 at 256K. The two older models were re-run so the build is not a variable.

  | Test | Qwen3.8-27B | Inkling 2 Mini | Qwen4-35B-A3B |
  |------|-------------|----------------|---------------|
  | Short replies (tok/s) | 21.0 | 40.3 | 68.7 |
  | Read near full context | 534 tok/s at 254K | 429 tok/s at 123K | 923 tok/s at 254K |
  | Codewords near full | 3 of 3 | 3 of 3 | 3 of 3 |
  | Tool script / Pi file tasks | 4 of 4 / pass | 4 of 4 / pass | 4 of 4 / pass |
  | Coding tasks (5, after reading diffs and running checks) | 5 of 5 in 301 s | 5 of 5 in 291 s | 5 of 5 in 116 s |
  | Debug / unclear / edge cases / refactor (of 10) | 10 / 7 / 9.1 / 10 | 10* / 7 / 10 / 9 | 1 / 10 / 0 / about 5 |
  | Four prompts (of 40) | 36.1 | 36 | about 16 |
  | Game, seed 1 / seed 2 | about 8.5 / 0 | 0 / about 5 | about 8.5 / about 8 |

  \* Inkling named the colour codes but ended with a hedge ("either ... or ..."); scored as
  named. Debug and unclear-request were scored on shuffled copies; the other parts were
  graded by running or reading code.

  - **The build changes nothing for the old models:** Qwen3.8 reads 534 tok/s at 254K here
    against 539 on b12774, and replies at 21.0 in both. Inkling reads faster than in the
    old table (429 against 231 at 123K), but the old run used another batch setting.
  - **Games differ a lot between runs of the same prompt:** Qwen3.8 seed 2 fails to start
    (`Cannot access 'flames' before initialization`, so the start screen never goes away).
    Inkling seed 1 ran out of reply tokens inside the code, so there was no file. Inkling
    seed 2 runs, but shows 0 foes from the start, so combat is not reachable. Qwen4 seed 2
    ignores `R` on the game-over screen. Games were not played by hand.
  - **Qwen4's problems are specific:** the empty edge-cases reply (all tokens went to
    reasoning) and missing the ANSI cause in the debug prompt. A lower thinking effort is
    untested.

- **192K on llama.cpp b12995 (2026-12-04, one run each, Qwen3.8 and Qwen4 and LFM3 at
  196,608 tokens):** the replies and the games of Qwen3.8 and Qwen4 were byte-identical to
  the 256K runs on b12973, so the scores above carry over. The coding tasks changed text
  but still passed.

  | | Qwen3.8-27B | Qwen4-35B-A3B | LFM3-1.7B |
  |---|---|---|---|
  | Read at 98K / 189K (tok/s) | 850 / 634 | 1501 / 1105 | 2050 / 1441 |
  | Decode at 189K (tok/s) | 12.2 | 45.9 | 56.4 |
  | Codewords at 98K and 189K | 3 of 3, 3 of 3 | 3 of 3, 3 of 3 | 3 of 3, 3 of 3 |
  | GPU memory at 189K (GiB) | 26.6 + 10.5 | 22.9 + 10.4 | 5.8 |
  | Coding tasks | 5 of 5 in 233 s | 5 of 5 in 84 s | 5 of 5 in 179 s |
  | Four prompts (of 40) | 36.1 | about 16 (high effort) | about 13 |

  At 256K the same models read 534 and 923 tok/s and used 30.6 + 11.8 and 24.2 + 11.1 GiB.
  192K is faster, lighter and loses nothing measured, so the 256K entries were cut to
  196,608. LFM3's games do not start (syntax and import errors).
- **Qwen4 at low reasoning effort (192K, b12995):** debug 10, unclear request 10, edge
  cases 10, refactor 10, so **40 of 40** against about 16 at high effort, in 11 minutes
  instead of 14. The edge-cases reply used 32,618 of the 32,768 token limit, so that 10 is
  fragile. Both games start and restart with `R` (not played by hand). Low is now the
  setting in `config.toml`.
- **Config changes (2026-12-04):** `[backend] binary_path` is b12995; the default model
  (`[model]`) is Qwen4-35B-A3B UD-Q6_K at low effort, 196,608 tokens; Qwen3.8-27B is a
  registry entry with its own cards and projector. Unsloth's `--load-mode`, `--lazy-mode`
  and `-ot` flags are not used: the default model loaded in 44 s and used 12.4 + 22.8 GiB
  without them. `config.local.toml` (the drafting profile) moved to b12995; its Qwen3.8
  stays at 128K for drafting.

Source: [Unsloth's Qwen4 page](https://unsloth.ai/docs/models/qwen4).

## Test queue from the Basalt model list (found 2026-12-04)

Basalt's release notes list several models we have not tried. GGUF files and sizes were
read from Hugging Face on 2026-12-04. Nothing is downloaded yet. Run one GPU job at a
time, and only after the 192K comparison finishes.

| Order | Model | GGUF (Unsloth) | Size of the Q6 file | Why |
|-------|-------|----------------|---------------------|-----|
| 1 | Qwen3.6-35B-A3B | `unsloth/Qwen3.6-35B-A3B-GGUF` (also an MTP variant) | UD-Q6_K 27.3 GiB, mmproj 0.84 | the predecessor of Qwen4, same size class; shows what Qwen4 gained |
| 2 | Gemma 4 26B A4B | `unsloth/gemma-4-26B-A4B-it-GGUF` | UD-Q6_K 21.6 GiB, mmproj 1.1 | a different family, MoE with vision, 262K context |
| 3 | Gemma 4 31B | `unsloth/gemma-4-31B-it-GGUF` | Q6_K 23.5 GiB, mmproj 1.1 | dense; a direct match for Qwen3.8-27B |
| 4 | Gemma 4 12B | `unsloth/gemma-4-12b-it-GGUF` | Q6_K 9.1 GiB | small and fast; could run on the RTX 4070 Ti Super alone (laptop candidate too) |

Use the same quant level as the others (UD-Q6_K where Unsloth offers it), 192K context
if that becomes the standard, and the settings on each model card. Each needs a
`config.toml` entry first, so ask before adding one.

**Not queued, too big for this PC (48 GB of video memory):**

- GLM-5.3-Flash: the smallest Unsloth file (UD-IQ4_XS) is 146 GiB.
- Hy4-flash: AngelSlim's smallest listed file is 132 GiB.
- ERNIE-5.5-Flash: only a preview, and only community GGUFs (no official or Unsloth one).
  Look again when a proper release appears.

## Qwen4 idle delay and Unsloth's flags (tested 2026-12-04)

With Qwen4 as the default model, the first request after the server sits idle takes
about 35 s, then runs at normal speed. The guess was that the memory-mapped weights were
paged out while idle, and that Unsloth's flags (`--load-mode mmap --lazy-mode on
-ot per_layer_token_embd=CPU`) would fix it. Test: start Inferix, send a 2,500-token
prompt after load, then after 5 and 15 minutes idle, each followed by an immediate repeat.
b12995, 192K, low effort, UD-Q6_K.

| Step | No flags | With flags |
|------|----------|------------|
| Load | 41 s | 41 s |
| First request after load | 1.5 s | 1.5 s |
| After 5 min idle | 35.4 s | 0.7 s (see below) |
| After 15 min idle | 36.3 s | about 36 s (from the server log) |
| Immediate repeat | 1.4 s | 0.7 s |

Findings:

- The delay starts within 5 minutes of idle and does not grow with longer idle.
- The llama-server working set stayed at 27 to 28 GiB the whole time, so the weights were
  **not** paged out. The paging theory is wrong.
- The with-flags run is unreliable. The server log shows a 34.8 s request at 22:11, about
  a minute before the script's "5 min" request, so the 0.7 s figure does not match it. The
  script then failed with a connection error at the 15-minute step, although the server
  log shows that request finishing in 36 s.
- Conclusion: the flags do not remove the delay, so they stay out of the config. The
  cause was found the next day: see the next section.

### Cause found: the Arc Pro B70 loses its video memory when idle (2026-12-06)

Sampling video memory every 30 s with no requests (Inferix idle, Qwen4 loaded):

| Time after the last request | NVIDIA 4070 | Intel B70 | llama-server RAM |
|-----------------------------|-------------|-----------|------------------|
| start | 10.8 GiB | 23.2 GiB | 33.8 GiB |
| about 2 min | 10.8 | 7.1, then under 0.1 | 33.8 |
| about 5 min | 10.8 | under 0.1 | 31.8 |

- The model is not unloaded by Inferix: `model_idle_timeout_secs` only guards model
  switching, and the llama-server process stays up. Windows or the Intel driver empties the
  B70's dedicated memory while the card is idle. The next prompt has to bring about 23 GiB
  back, which fits the roughly 35 s first-request delay. The earlier test missed it because
  it tracked only RAM.
- Samples were 30 s apart, so the exact eviction time is not known (between 1.5 and 2 min
  here). Not yet confirmed by timing a request while the memory is out.
- Reported elsewhere (Intel community forum and a llama.cpp issue, not read by us): a known
  Windows (dxgkrnl) behaviour for a headless compute card on Vulkan, 30 to 70 s after the
  last request. Power-plan settings reportedly do not help.
- Options, in the order to try:
  1. **Dummy display plug** in the B70 (the user is trying this). Check by rerunning the
     6-minute idle sampling and timing the first request.
  2. **Keep-alive ping:** a 1-token request every 25 to 30 s from a scheduled task. A
     built-in Inferix option would be a code change and needs a plan first.
  3. SYCL instead of Vulkan (earlier SYCL results were slower), or Linux for the B70.

## Capping thinking, and switching to Inkling from Pi (2026-12-09)

**Problem.** In long agent sessions Qwen4 at effort `low` sometimes thought for 10,000 to
16,000 tokens before a small step. In one laptop session (149 turns before the cap) the
median turn thought for 309 tokens, but 10% ran past about 5,000 and the longest was about
16,000.

**What does not work.** Inferix drops any `reasoning_effort` a client sends
(`src/server/openai_request.rs`), so Pi's thinking level has no effect; the effort is fixed
by `chat_template_kwargs` in the config. `reasoning_effort = "off"` fails on Qwen4 when the
global settings also enable thinking ("Conflicting thinking settings").

**What we did.** Added llama-server's own cap to `[backend] extra_flags` in `config.toml`:
`--reasoning-budget N --reasoning-budget-message "Thinking budget reached. Answer now."`.
It applies to every model. No Inferix code change. Also added a "Simple Tasks" rule to Pi's
`append_system.md` (act directly on small changes); it applies only on the machine that
has the file.

Short test (4 prompts from the project, one run each, cap 2,048 against none): the cap was
never reached and nothing got worse, so the test shows no harm but no benefit either.

Live check, laptop session (cap 2,048, 41 turns against 149 before):

| | Before | Cap 2,048 |
|---|---|---|
| Thinking per turn, mean | 6,851 chars | 4,502 chars |
| 90th percentile | 21,271 chars | 8,675 chars |
| Longest | 65,870 chars | 9,055 chars |
| Turns at the cap (over 8,000 chars) | 37 of 149 | 15 of 41 (37%) |

The long tail is gone, but 37% of turns were cut off. The biggest capped turns (9,000 to
11,000 output tokens) were large file writes, not thinking. Estimates from the uncapped
turns, with 4.3 characters per token: cap 2,048 cuts about 24% (observed 37%), 4,096 about
11%, 8,192 about 5%. The cap was then raised to **8,192** (2026-12-09) so it only stops the
runaway turns. To re-check: compare thinking per turn in the laptop's Pi session file
(thinking is stored apart from the answer; the Inferix log counts them together).

**Switching models from Pi.** Inkling 2 Mini was already in `config.toml` (B70 alone,
128K, ubatch 256, effort high). It is now in Pi's `models.json` (`local-server`) and
`settings.json` (TQL server list), with image input, and its `mmproj-F32.gguf` (1.2 GiB)
was added to the config entry (the first setup left vision out by mistake). Inkling was set to
128K at first. A Pi session filled that window (finish=length), so the entry went to **192K (196,608)**
on 2026-12-10 and was tested with the sweep on the B70 alone, ubatch 256, b12995:

| Step | Result |
|------|--------|
| Load | 42 s; 23.9 GiB on the B70 (about 8 GiB free) |
| Short prompts, decode | 40.1 tok/s |
| 98K-token prompt | read 475 tok/s (226 s), decode 27.3 tok/s, 3 of 3 planted facts found |
| 189K-token prompt | read 344 tok/s (**705 s**, nearly 12 minutes), decode 22.7 tok/s, 3 of 3 found; 24.0 GiB |
| Follow-up with the cache warm | 5.8 s, correct |
| Tool checks and Pi file tasks | all 4 and both passed |

It fits, and recall holds at 189K, but the first read of a near-full prompt takes about 12
minutes, and reading slows from 475 to 344 tok/s past 100K. Replies after that use the cache.

Switch tests (2026-12-09 to 10), Qwen4 and Inkling:

- **Admin load works both ways:** `POST /v1/admin/load` took Qwen4 to Inkling in 80 s (with
  the vision file) and back in 42 s. Each answered a test request with the right model.
- **A client-triggered switch failed.** With `model_idle_timeout_secs` at 120, a request for
  `Inkling-2-Mini` started a switch, and llama-server exited about 20 ms after launch with
  no error text. The reload of Qwen4 failed the same way, and nothing was left running
  until Inferix was restarted. The launch arguments were normal. Not explained. Guess:
  `trigger_model_switch` (`src/server/mod.rs`) kills the old process and starts the new one
  at once, and the crash watchdog or the dying old process may be read as the new one
  exiting. Fixing it is a code change and needs a plan first.
- **The test also cut off a live laptop session** (the 120 s guard allows a switch during a
  few minutes of quiet in an agent run). The setting was put back to **1800**.
- A failed switch used to leave Inferix with no model at all. Fixed in phase 37 (PR #11): the
  previous model is started again, and the exit status of a failed llama-server is logged.
- Pi cannot call the admin route, so switching from Pi is **not reliable yet**. For now use
  `/v1/admin/load` (or restart with the other model as the startup model).

## Higgs Audio v3 TTS 4B (Boson AI, found 2026-12-21): voice cloning to test

Source: `multimodalart/higgs-audio-v3-tts-4b-transformers` on Hugging Face, a packaging of
`bosonai/higgs-audio-v3-tts-4b` (weights copied unchanged). Some users say its voice cloning
is close to ElevenLabs; not checked by us. Not downloaded, loaded or benchmarked.

- A Qwen3-4B backbone with a multi-codebook audio head, so it should fit one card in bf16.
  Needs `transformers >= 5.5` and the `bosonai/higgs-audio-v2-tokenizer` for reference audio
  and decoding. English only per the card.
- Clones a voice from a reference clip, with an optional transcript of it.
- **Licence: research and non-commercial only** (Boson Higgs Audio v3 licence, 2026-05-21).
  Any commercial or hosted use needs a separate written licence from Boson. In our
  capability guide this is `research-personal`, not usable for a product.
- **It loads code from the repository (`trust_remote_code`).** Read `modeling_*.py` and
  `configuration_*.py` first, or use the upstream `bosonai` repository, and run it in its
  own virtual environment as with the other media workers.

To test: blind comparison of cloned voices against Qwen3-TTS, ZipVoice and Pocket-TTS on the
same reference clips and sentences (similarity, naturalness, speed), then decide whether it
is worth a worker and a catalog entry given the licence. Add the result to
[`model-results.md`](model-results.md).

## Local LLM Leaderboard (Hugging Face OpenEvals, found 2026-12-22)

`huggingface.co/spaces/OpenEvals/local-llm-leaderboard` scores specific GGUF, EXL3 and FP8
quants served by llama.cpp, TabbyAPI and vLLM on agentic tasks: DeepSWE (113 coding tasks) and
Terminal-Bench 2.1, Pi harness, 262,144 context, default reasoning effort, one attempt. Its
data is a static `results.json` in the Space. The 95% interval on DeepSWE is about +/-9
points, so close rows are ties.

| Model and quant (Pi rows) | DeepSWE pass rate | Memory it needs |
|---|---|---|
| DeepSeek V4.1 Flash UD-Q2_K_XL / UD-IQ2_XXS / UD-IQ1_S | 82.3% / 77.0% / 73.5% | 201 / 167 / 124 GB |
| Muse Glimmer 1.5 Q8_0 | 73.5% | 33 GB |
| Muse Glimmer 1.5 NVFP4 | 65.5% | 20 GB |
| **Muse Glimmer 1.5 UD-Q4_K_XL (ours)** | 64.6% | 20 GB |
| **NemoChonk-Nano-95B-A7B UD-Q4_K_XL (ours)** | 59.3% | 57 GB |
| Qwen4 Q8_0 / UD-Q4_K_XL | 59.3% / 54.9% | 45 / 32 GB |
| Qwen3.8-Flash-Next UD-Q4_K_XL | 54.9% | 91 GB |
| Inkling 2 Mini UD-Q4_K_XL | 38.9% | 23 GB |

- **Agrees with us:** Glimmer above Qwen4; Inkling far behind; DeepSeek strongest but too large
  for 128 GB of RAM plus 48 GB of video memory.
- **Differs from us:** our four-prompt suite scored Glimmer and Qwen4 both 40/40, so it cannot
  separate strong models; the leaderboard does. NemoChonk is level with Qwen4 Q8_0 (59.3%) and
  takes about four times as long per task as Glimmer, so it gives no quality gain for its size.
- **Acted on:** Glimmer Q8_0 downloaded and measured (registry entry, optimization history),
  and the curated quality order (`scripts/eval/quality-notes.toml`) cites these figures.
- **Caveats:** one attempt per task; reasoning effort is the model's default, not our `high`;
  no rows for Gemma 4, GLM-4.7-Flash or gpt-oss; the index also includes Terminal-Bench, not
  read here. Re-check the Space when a model we run is re-quantised or a new one appears.

### NemoChonk score disputed (2026-12-25)

Unsloth's NemoChonk page says the leaderboard's llama.cpp chat template stripped the model's
thinking between turns, which understates it: their re-run with thinking kept scored 72.2% on
DeepSWE against the leaderboard's 54.5% for their Q8_K_XL, and used about a quarter of the output
tokens. They say Hugging Face is re-running it. The claim comes from the quant's publisher and
Hugging Face has not confirmed it.

Our own check (2026-12-25, `reasoning_preserve = true`, Pi, 30 UltraTerminal tasks, one attempt):
NemoChonk passed 7 of 27 graded, Glimmer Q8_0 13 of 26 and Qwen4 14 of 27. Keeping thinking did
not close the gap, and NemoChonk often gave up early on easy tasks. So "no quality gain for its
size" stands for our setup, with a small sample. Re-check once Hugging Face publishes its re-run.

### Muse Glimmer 1.5 Uncensored (AtomicChat, added 2026-12-25)

An Apache-2.0 release of Glimmer with the refusal direction removed (rank 1, strength 1.1, marked
experimental by its authors), in many quants plus a LoRA, a vision projector and DFlash drafters.
Downloaded Q8_0 and the F16 projector, both matching the published SHA-256. On the same 30
UltraTerminal tasks it passed 13 of 27 graded (12 against 13 on the 26 tasks both graded), level
with Glimmer Q8_0, with the base model's Q4_K_M DFlash drafter loading and running. Not yet
measured: speed with that drafter, whether it still refuses, and quality on our own work. Config
entry: `Muse-Glimmer-1.5-30B-Uncensored-Q8-dflash`.
