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
- **Next:** the user decides whether to move `[backend] binary_path` to b12973. It affects
  every model, so the others need a smoke test first.

Source: [Unsloth's Qwen4 page](https://unsloth.ai/docs/models/qwen4).
