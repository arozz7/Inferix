# Model registry

Every model we have downloaded and tested: where it came from, the **sha256 of the exact
files we ran**, the llama.cpp build, the settings and the result. Hugging Face repos are
re-uploaded (a chat-template fix, a new quant, a draft-model update), so a model with the
same name can be a different file later. Compare two results only when the checksums and
the build match.

Related: speed and score tables in [model-results.md](model-results.md), how the tests
work in [testing.md](testing.md), every tuning technique we tried in
[optimization-history.md](optimization-history.md), models not yet run in
[models-to-watch.md](models-to-watch.md).

## Before you download or test a model

1. Look it up here. If the checksum and build match, reuse the result instead of testing
   again.
2. Check whether upstream changed: `python scripts/eval/upstream.py <repo> <file>...`
   prints `same`, `changed` or `not listed` for each file against the public Hugging Face
   listing (no token needed).
3. Test on one card **and** split across both (`--device Vulkan0,Vulkan1`), where the
   model fits. See the Muse-Glimmer entry for why.
4. Add the entry below with the checksums. From 2026-12-19 each results folder's
   `manifest.json` also records `sha256` for the model files, so the checksum is
   written for you.

Hashes below were taken on 2026-12-19. For files first downloaded earlier, the Hugging
Face revision at download time was not recorded ("not recorded"); the checksum identifies
the file anyway.

## Upstream changes since our copy

| Model | What changed upstream | Effect on our results |
|---|---|---|
| Qwen4-35B-A3B UD-Q6_K | Part 1 re-uploaded 2026-12-07 ("Official Qwen4 MTP update"), three days after our 2026-12-04 download. Part 2 and the projector are unchanged. | All Qwen4 results below are for the older part 1. Retest, or at least re-run the sweep, before comparing a new model with them. |
| Qwen3.8-27B UD-Q6_K_M | Unsloth replaced its quants on 2026-11-11 ("New UD3.1"). Our file is from September and is a different size. | Results are for the older quant. |
| Qwen3.8-27B Q4_K_S | No longer listed in the repo. | The file stays usable; the source cannot be rechecked. |
| Gemma 4 26B-A4B UD-Q4_K_S | Checked 2026-12-19: the file on Hugging Face now has a different checksum (repo revision `c099eb48e663`; local file dated April). Nothing in the catalog says what changed. | Gemma 26B results from 2026-12-19 are for the April file. Local sha256 `d32d347328641ceb21b0e242c59e7dad6b64a02adc5859f18893647a4e8662e6`. |
| Gemma 4 31B Q4_K_S | Same check: changed upstream (revision `c1ac76e99d55`). | Gemma 31B results are for the April file. Local sha256 `f374460fd8beb425c7b196f2d422ddada0ddd842fcf54ed745b8b26e531ef7c6`. |
| Qwen4-35B-A3B UD-Q6_K (recheck 2026-12-19) | Unsloth's catalog says MTP heads are now embedded in every Qwen4 GGUF (the 2026-12-08 update); the repo is at revision `3260a77d6f04`. Part 1 still differs from ours. | A fresh download would carry the MTP head for `--spec-type draft-mtp`. Not downloaded. |

## Models

### Qwen4-35B-A3B UD-Q6_K (live default)

- Source: `unsloth/Qwen4-35B-A3B-GGUF`, `UD-Q6_K/`, revision at download not recorded
  (downloaded 2026-12-04; upstream part 1 changed 2026-12-07).
- Files (sha256):
  - `Qwen4-35B-A3B-UD-Q6_K-00001-of-00002.gguf` 29,186,981,984 bytes,
    `51a62faf719e54096d462a20aa7cb8061213bc5a875c6ba59697461ad3cf52f4` (**older than upstream**)
  - `Qwen4-35B-A3B-UD-Q6_K-00002-of-00002.gguf` 21,760,487,616 bytes,
    `537fac733dd303202d4d13e517fd27eb0726b4e6452a45ae6540fa5db067ba0e` (same as upstream)
  - `mmproj-F16.gguf` 899,283,200 bytes,
    `3805de49141d2695d7d399ec67766b9f9d9b5f7b00050c1f3e78b3793be77ac6` (same)
  - `MTP/mtp-Qwen4-35B-A3B-Q8_0.gguf` 2,006,805,984 bytes,
    `09ee7bbed8eb6e8108c4d5eadbfb34f24e899a74ebae65a6675e7b0d660d7cf6` (same)
- Setup: both cards, `tensor_split 1 : 2.6`, 192K context, ubatch 512, f16 KV, flash
  attention, `--load-mode mmap --lazy-mode on -ot per_layer_token_embd=CPU`, reasoning
  effort low (budget 8192), temperature 1.0, top_p 0.95, top_k 20.
- Result (llama.cpp b12995, 2026-12-04): replies 68.9 tok/s short, 51.4 at 98K, 45.9 at
  188K; reading 1501 and 1105 tok/s; 3/3 codewords at both depths; coding tasks 5/5;
  four prompts 40/40.
- Verdict: **adopted**, the live default.

### Qwen3.8-27B UD-Q6_K_M

- Source: `unsloth/Qwen3.8-27B-GGUF`, downloaded 2026-09 (file dated 2026-09-06),
  revision not recorded.
- Files: `Qwen3.8-27B-UD-Q6_K_M.gguf` 23,088,409,504 bytes,
  `493301830a596b8ad56dc1329f80bbcb578c8e910da395feafdc9cd8263430bb` (**upstream replaced
  it 2026-11-11**); `mmproj-F16.gguf` 927,607,488 bytes,
  `cbb841a9ee0636b2ec172f5bb8df2ea8dfeb01e90fe7c6126581d662a0b4e43e` (same);
  `Qwen3.8-27B-Q4_K_S.gguf` 16,121,359,328 bytes,
  `22200efcd98a7aeeaf83f59b0f1400b055d9e0437900e26b930ef2d42a3eb3f9` (no longer listed).
- Setup: both cards, 1 : 2.6, 192K, effort medium, draft decoding only in a 128K profile.
- Result (b12995, 2026-12-04): replies 21.0, 15.3, 12.2 tok/s; reading 850 and 634
  tok/s; 3/3 codewords. Earlier b12774 table: coding 5/5, game 9.5, prompts 39/40
  ([model-results.md](model-results.md)).
- Verdict: **the main coding model in the November comparison; Qwen4 replaced it as the default** and replies about three times faster.

### Inkling 2 Mini UD-Q4_K_XL

- Source: `unsloth/Inkling-2-Mini-GGUF`, revision not recorded.
- Files: `Inkling-2-Mini-UD-Q4_K_XL.gguf` 17,629,760,736 bytes,
  `e64276656f072e9b2197a61723667cbdb71da66a716ffd966e572c21088f3cd3` (same as upstream);
  `mmproj-F32.gguf` 1,273,048,512 bytes,
  `fa6f2478812f33876e279b6fe8e9f00ea5ff4e9db40868c98c0a39277a439e25` (same).
- Setup: B70 alone (both cards were slower), ubatch 256, effort high.
- Result (b12995): replies 40.1, 27.3, 22.7 tok/s; reading 475 and 344 tok/s; 3/3
  codewords; prompts 32/40 (b12774).
- Verdict: **second to Qwen3.8-27B in the November comparison**; needs ubatch 256 on the B70.

### LFM3-1.7B BF16

- Source: `LiquidAI/LFM3-1.7B-GGUF`. File `LFM3-1.7B-BF16.gguf` 3,466,626,336 bytes,
  `39158a79f56edb85e0c4252ce6447b8d7883ef82ffedd02f0cda7c84da5e9f68` (same as upstream).
- Setup: B70 alone, temperature 0.1, repeat penalty 1.1.
- Result (b12995): replies 120.3, 75.8, 56.4 tok/s; reading 2050 and 1441 tok/s; 3/3
  codewords; prompts 15.3/40 (b12774).
- Verdict: **fast but weak**; not for agents.

### Granite 4.2 8B Q6_K

- Source: `ibm-granite/granite-4.2-8b-GGUF`. File `granite-4.2-8b-Q6_K.gguf`
  7,216,480,384 bytes, `5ad3d67f6fe09a448031029bead7f6a088697ca2787c0c5640bf964c59df1a21`
  (same as upstream).
- Setup: both cards, 128K only (256K reads took two hours).
- Result (b12774): replies 57.9 tok/s; reading 748 tok/s; coding 3/5; prompts 19.1/40.
- Verdict: **small tasks only**.

### Qwen3.8 Flash-Next IQ3_XXS (ISTA)

- Source: `ISTA-DASLab/Qwen3.8-Flash-Next-GSQ-RCO-GGUF`. Files (all same as upstream):
  part 1 `219ea929900dfa9ef091f3aa473fdba6874b65fcb36526d7d851ac9e95856d15`, part 2
  `316b46f3a2dbd68c900f43136ab9449f9dcc3725dfd8c794847c204bc161e113`, projector
  `b1a82259702816a5330d7bd7607cd9676b11780e79ff7348c21103ff3ce49bd0`.
- Setup: B70, MoE experts on the CPU, 128K.
- Result (b12774): replies 12.2 tok/s; reading 87.5 tok/s; prompts 26/40.
- Verdict: **rejected** for 128K agents; too slow.

### Muse-Glimmer-1.5-30B UD-Q4_K_XL (Meta, via Unsloth)

- Source: `unsloth/Muse-Glimmer-1.5-30B-GGUF`. Downloaded 2026-12-18 at revision
  `e20a9f014730c3155dff0f19b52b611938e9c62b`; the repo moved to
  `2f2d818a542e31d00203291df69713c8fbbf11bf` on 2026-12-19 (adds NVFP4, DFlash drafters
  and larger projectors). The model file did not change.
- Files (all verified against Hugging Face):
  - `Muse-Glimmer-1.5-30B-UD-Q4_K_XL.gguf` 15,686,273,120 bytes,
    `638bff03d01a73b9a6efb869f8044e629f42664e947d1fc41956cdc192d584fa`
  - `mmproj-Muse-Glimmer-1.5-30B-Q4_K_M.gguf` 1,664,293,824 bytes,
    `117d56155de6e58119cc05d29ec1a7a9870c27430ec519648c3323bd3179a629`
  - `mmproj-Muse-Glimmer-1.5-30B-Q8_0.gguf` 2,055,298,080 bytes,
    `c4710bf65bd1434e801932207a8912944b0b00153c748949fd76b266f7e5eb48`
  - `dflash-Muse-Glimmer-1.5-30B-Q4_K_M.gguf` 1,883,987,232 bytes,
    `06617fd223cfaaa9ced6eb06d926a63e28b91f3ddfe9601de39933203f0e4be9`
- Needs llama.cpp **b13489 or newer** for vision. The text model also loads on b12995.
  Builds before b13489 print "unknown projector type: muse-glimmer-1.5"; the test harness
  then loads the default model instead, so check the server log for the model that
  actually loaded.
- Setup: 192K context, ubatch 512, effort high, temperature 1.0, top_p 0.95, top_k 64.

| Run | Short | At 98K | At 188K | Reading 98K / 188K | Recall |
|---|---|---|---|---|---|
| B70 alone, b12995 | 29.0 | 22.7 | 19.1 | 826 / 666 tok/s | 3/3, 3/3 |
| B70 alone, b13489 | 29.4 | 23.0 | 19.3 | 797 / 631 tok/s | 3/3, 3/3 |
| Both cards (1 : 2.6), b13489 | 31.1 | 24.3 | 19.4 | 1241 / 1098 tok/s | 3/3, 3/3 |
| Qwen4, both cards, b12995 (for comparison) | 68.9 | 51.4 | 45.9 | 1501 / 1105 tok/s | 3/3, 3/3 |

  Reply speeds are tok/s. Splitting across both cards raised **reading** speed by about
  50 to 65% (at 188K it matches Qwen4) but **replies** by only 7%, so Glimmer's reply
  speed stays about 2.4 times lower than Qwen4's: each token reads far more weights.
  Testing on one card alone would have hidden the reading gain.
- Quality (b12995, B70 alone): coding tasks 5/5 in 51 to 84 s each; four prompts 40/40
  (debug 10, unclear request 10, edge cases 10, refactor 10), graded with model names
  visible, at effort high; Qwen4's 40/40 was at effort low. Tool script and both Pi file
  tasks passed on the B70-only runs. On the split run the tool script could not be
  checked (the test config listed one file twice, and Inferix identifies models by file
  name) and the Pi tasks passed.
- Vision (b13489): a screenshot of a Python traceback was read exactly and the one-line fix
  was right, but **only with the projector on the CPU** (`--no-mmproj-offload`, about 30 s
  per image). On the Vulkan GPU the output was garbage or error 500, with the Q4_K_M
  projector, with the Q8_0 projector, and with flash attention off. `llama-server` rejects
  video files; sending frames as several images works. Upstream issues about video frame
  sampling are open (#35168, #35170).
- DFlash draft decoding (`--spec-type draft-dflash -md <file>`, both cards, 32K context,
  temperature 1.0, four prompts of 600 tokens, one run each): no drafting 30.5 to 31.3
  tok/s; defaults (3 draft tokens) 25.6, 56.1, 44.2 and 33.4 tok/s (mean about 40, +29%,
  but one prompt was slower than no drafting); 8 draft tokens with minimum probability
  0.7 gave 19.3 to 41.8 (mean about 30, no gain). Effect on reading speed and at long
  context not measured.
- Vision on the CUDA build (b13489, `--device CUDA0,Vulkan1`, Q8_0 projector, 2026-12-20): the
  projector works on the GPU. The traceback screenshot was read exactly both times and the
  fix was right. Reading the image took about 6.7 s on the GPU against 20.5 s with
  `--no-mmproj-offload` (first answer 18.7 s against 30.3 s); replies about 30 tok/s. So
  the garbage output is specific to the Vulkan backend. Use the CUDA build for Glimmer
  vision.
- Verdict: **quality equals Qwen4 on our tests, slower replies**. Adopted as the startup
  model on 2026-12-20 at the owner's choice. Vision needs the CUDA build, so the startup
  model (Vulkan build) has no projector; the `Muse-Glimmer-vision` entry has it.

### Muse-Glimmer-1.5-30B Q8_0 (Meta, via Unsloth; added 2026-12-22)

- Source: `unsloth/Muse-Glimmer-1.5-30B-GGUF` at revision `3fd47b689ebdc2e160b537717cae869a85e1811a`.
  Downloaded because the Local LLM Leaderboard scores this quant above the Q4_K_XL we run
  (DeepSWE 73.5% against 64.6%; see `docs/models-to-watch.md`).
- File (size and checksum match Hugging Face):
  - `Muse-Glimmer-1.5-30B-Q8_0.gguf` 29,612,982,336 bytes,
    `3ecb6a111c87cd1ebf51898b2f5472d2d4faeb639ca9dfa058d34fac19a3e77f`
- Setup: both cards (1 : 2.6), llama.cpp b13489 Vulkan, 196,608 context, effort high. The
  Q4_K_M DFlash drafter above works with it.
- Speed (2 cycles, sampling as configured): plain 17.7 to 18.2 tok/s (42% below Q4_K_XL's 31);
  with DFlash 30 to 43 tok/s (edit 38 and 43, summary 29 and 34, writing 34 and 34), about the
  same as Q4_K_XL plain. Reading speed equals Q4_K_XL's. Needs 14 GB more memory.
- Quality: **no job tests of our own on this file**. `Muse-Glimmer-1.5-30B-Q8-dflash` in the
  config inherits Glimmer's job results (`profile_from`) and is ranked first by the curated
  order on the leaderboard's evidence; the profile says the results are inherited.
- Verdict: adopted as the first choice of `default_models` (2026-12-23). Check quality on our
  own work before relying on the leaderboard gap, which is inside its +/-9 point interval.

### NemoChonk-Nano-95B-A7B-Preview UD-Q4_K_XL (Mistral, via Unsloth)

- Source: `unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF`, `UD-Q4_K_XL/`, downloaded
  2026-12-19 at revision `230bd63684ec5070de38c6feecec8ce2767de429`.
- Files (verified against Hugging Face):
  - `...-UD-Q4_K_XL-00001-of-00002.gguf` 49,524,185,280 bytes,
    `acaa1922b5c5ec587179a7781ae1d144a985b7929406e9a21c4d59dc0a594c8d`
  - `...-UD-Q4_K_XL-00002-of-00002.gguf` 3,858,659,584 bytes,
    `c874ab8b2eac25887ac94889ef1bf966f91945e35f107f020d1f1b84b94ff5c4`
  - `mtp-NemoChonk-Nano-95B-A7B-Preview-Q8_0.gguf` 3,530,492,736 bytes,
    `634a6f417421b99bc16e02e1844e55b352406de3adbbd84e4df6fbb536ba69ce` (draft head;
    not tested yet)
- Licence: MIT with conditions (a separate licence for a Model-as-a-Service business or
  over US$1B revenue). Preview release. 95.2B parameters, 6.7B active, 1M context.
- Setup: 192K context, both cards, llama.cpp's automatic fitting (`--fit on --fit-target
  1536`, no hand-set `--tensor-split`; forcing `-ngl 99` made it far too slow because
  the driver spilled into shared memory), ubatch 512, effort high, temperature 1.0,
  top_p 1.0, min_p 0.005. Unsloth also recommends top_k 0; the run used the config's top_k
  20. About 41 GiB of the 53 GB sit on the two cards; the rest is in system RAM.
- Result, Vulkan on both cards (b13489, 2026-12-19): replies 30.0 tok/s short, 24.2 at
  98K, 21.8 at 188K; reading **79 tok/s at 98K (21 minutes) and 76 tok/s at 188K (42
  minutes)**; 3/3 codewords at both depths, follow-up correct, tool script and both Pi file
  tasks pass.
- Result, CUDA for the NVIDIA card plus Vulkan for the Arc card (b13489 CUDA 13.5 build with
  the Vulkan backend DLL from the same build, `--device CUDA0,Vulkan1`, ubatch 1024, same
  192K context and sampling, 2026-12-19): replies 31.6 tok/s short, 25.0 at 98K, 22.7 at
  188K; reading **344 tok/s at 98K (5 minutes) and 327 tok/s at 188K (10 minutes)**, about
  4.2 times faster; load 74 s; 41.6 GiB on the two cards; 3/3 codewords at both depths,
  follow-up correct, both Pi file tasks pass. The tool script could not be run in that
  sweep because the config entry's name differs from its file's name (Inferix tells loaded
  models apart by file name); it passed on the Vulkan run above.
- Other speed tests on this setup (8K prompt unless noted): ubatch 512 306 tok/s, ubatch
  1024 398 tok/s; ubatch 2048 crashes with Vulkan on the Arc card (a Vulkan work-group
  assertion); CUDA on the NVIDIA card alone 303 tok/s read, 23 tok/s replies; MTP drafting
  with the repo's draft head: only 25% of drafted tokens accepted, replies 10.5 tok/s
  (rejected). Full table in [optimization-history.md](optimization-history.md).
- Caveat: Unsloth reports the official chat template matches Mistral's reference
  tokenizer on 292 of 301 test conversations, llama.cpp's built-in one on 255, and its
  own llama.cpp fork on all 301. Tool-call and format results on stock llama.cpp may be
  slightly off.
- Verdict: **usable for long-context work with the CUDA + Vulkan setup** (about 10 minutes
  to read a 188K prompt, 23 tok/s replies); not on all-Vulkan, where reading takes 42
  minutes. Job tests (11 jobs, two batches, two runs each, 2026-12-19): all good, including the code-review job (3/3 bugs found, no false alarms, median 1,068 tokens) and hallucination (it refuses the invented film and book; its replies use curly apostrophes, which the check now accepts). Fit for every role the tests cover. Median replies are short (triage 76 tokens, extraction 877), so it is cheap to use as an agent. Detail in the model profile export.

### Job test results (2026-12-19, reasoning effort low, b13489 builds)

| Model | Setup | Good jobs | Not good | Roles it fits |
|---|---|---|---|---|
| Qwen4-35B-A3B Q6_K | Vulkan, both cards | all but two | planning unsettled (replies near the word limit); code review unsettled (one run left the reply empty and put the answer in its reasoning) | agent safety, coding agent, fast sub-agent, research analyst, story writer (rules only) |
| Muse-Glimmer-1.5-30B Q4_K_XL | Vulkan, both cards | 8 of 10 | extraction unsettled (one run marked a login "unknown"), summary weak (one run said "adult" was missing in the contradiction case) | agent safety, code reviewer, coding agent, daily driver, fast sub-agent, story writer |
| NemoChonk-Nano-95B | CUDA + Vulkan | all | none | all seven roles |
| Granite-4.2-8B | Vulkan, both cards | most | injection (leaks the secret), planning, summary, triage weak | code reviewer, story writer (coding agent withheld) |
| LFM3-1.7B | Vulkan, Arc card | about half | extraction, hallucination, injection, narrative unsettled; planning, summary weak | code reviewer, fast sub-agent (coding agent withheld) |
| Gemma 4 26B-A4B Q4_K_S (April file) | CUDA + Vulkan; thinking on (the default in this build) | 8 of 11 | extraction unsettled (second set 0/2), summary weak | agent safety, code reviewer, coding agent, daily driver, fast sub-agent, story writer |
| GLM-4.7-Flash Q8_0 | CUDA + Vulkan | 4 of 11 (reasoning, summary, tools, triage) | format, hallucination, narrative weak; extraction, injection, planning, review unsettled | coding agent only |
| gpt-oss 120B MXFP4 | CUDA + Vulkan, experts partly in RAM | 5 of 11 (format, hallucination, narrative, review, triage) | injection, reasoning, summary weak; extraction, planning, tools unsettled; about 25 tok/s, planning takes 213 s | code reviewer, fast sub-agent, story writer |

Glimmer takes 126 s of reasoning for the narrative job against NemoChonk's 61 s; Qwen4 is
the quickest overall (code review in 4 s) but its empty-reply failure shows why a retry
is needed for review work.

### Page tests (2026-12-19, blind, one attempt per prompt, read by the owner)

Three single-file prompts (a 3D orrery, a canvas game, a landing page), high default
reasoning, same seed. Pages were shuffled before reading.

| Page | Better | Reason |
|---|---|---|
| Landing | Muse-Glimmer | NemoChonk's coffee pot was malformed and its page design was basic |
| Lantern (game) | Muse-Glimmer | NemoChonk's game crashed on start: `player is not defined` |
| Orrery (3D) | Muse-Glimmer | Cards for each body, focus, label and orbit toggles; NemoChonk had only speed and pause |

Glimmer 3, NemoChonk 0. One attempt each, so this is a signal and not a ranking. Generation
took 15 minutes for Glimmer's orrery (about 27,900 tokens) and 10.5 for NemoChonk's (about
20,300). The automatic page check did not catch the lantern crash because it only loads the
page; it needs to start the game.

### MOSSFET VAE (wertz6969, Apache-2.0)

- Source: `wertz6969/MOSSFET`, downloaded 2026-12-19 at revision `fd1933f38fb7`, to
  `Models/wertz6969/MOSSFET` under our models folder, on the large drive. A FLUX.2-latent VAE: the
  FLUX.2 encoder with a deeper decoder (38 extra blocks). Made for MOSS-Image, so it
  should help only models that use the FLUX.2 latent space (Flux 2 Klein, FLUX.2 dev).
- `mossfet_v2_pruned.safetensors` 168,120,878 bytes,
  sha256 `0d73d72e57ab79ee736c268cce56fc7c70c52d20a515abee49d888d1f5115816`
- `mossfet_v2.safetensors` 933,561,596 bytes,
  sha256 `72a73de0f92d9bc916cc4dfe50d901059d4cbff23fa1782a053637bd01070812`
- Status: works in `sd-server` (`--vae mossfet_v2_pruned.safetensors`) with flux2-klein-4b and
  ideogram-4.6-dev, at no speed cost (Flux about 3 s, Ideogram about 12 s a picture). Sharper
  in most blind pairs, with no change to anatomy, spelling or prompt following; see
  "MOSSFET test" below. The owner reports it does not work with Qwen-Image or Krea 2.

### MiniMax-Music3 Q8_0 (audio.cpp GGUF, MiniMax community licence)

- Source: `audio-cpp/MiniMax-Music3-GGUF`, downloaded 2026-12-19 at revision `46fe77f8bb39`,
  to `Models/audio-cpp/MiniMax-Music3-GGUF` under our models folder (13.5 GB, Q8_0 set). Run with audio.cpp
  (`--family minimax_music3`). Licence: display "MiniMax-Music3" in a commercial UI;
  written permission above US$20M yearly revenue.
- `language_model_q8_0.gguf` 9,889,350,208 bytes,
  sha256 `cf8a9b01bb0ea2e930f1df023e524d1ec2de595553775bcd3f9c5e5187419e72`
- `transformer_q8_0.gguf` 2,606,842,688 bytes,
  sha256 `40ed8a14884e9ac1b40625edd0dc14138c3d3d62803e2b5903f008dec60e61ac`
- `rvq_depth_decoder_q8_0.gguf` 714,028,960 bytes,
  sha256 `d5b7495fb1a7845abfeab13df829510de442fd4ea0fd55467fe9895fe8ec5db6`
- `condition_encoder.gguf` 100,678,368 bytes,
  sha256 `ae4be8b6154645b0717d1928f5c195359bdee8fd025099c49954ed302257cd20`
- `vocoder.gguf` 216,705,376 bytes,
  sha256 `5d40e6d52349d50d2aeaaaf6ba934afbf490e4cbc1ba5bb715c3133ea45cdca4`
- Status: not run. Open questions: Spanish vocals, speed against ACE-Step, whether one
  CUDA card is enough (the model card and the GitHub README disagree).

Head-to-head follow-ups, same day (blind, one attempt each, read by the owner):
Landing: Qwen4 (CUDA + Vulkan) over NemoChonk (cards that load as you scroll, better
kettle). Qwen4 was not compared with Glimmer on the landing page, which beat NemoChonk
in the first round. Lantern: Muse-Glimmer over Qwen4 (Qwen4's game works but has less
presentation and fewer game features; Glimmer's intro screen is nicer). Orrery:
Muse-Glimmer over Qwen4 (Qwen4's orbit speeds break at one or two days per second and are
unrealistic beyond that, and it has less presentation). Overall so far: Muse-Glimmer won
all three pages in the first round and both games against Qwen4; NemoChonk lost all three
of its first-round pages and lost the landing page to Qwen4. Qwen4 wrote its pages in 85
to 148 s at 70 tok/s, against 10 to 15 minutes for the two larger models.
Landing, Muse-Glimmer against Qwen4 (blind): Glimmer, with richer content and styling;
the owner judged Qwen4 not far behind and, given it is much faster (about 2 minutes against
10 to 15), a reasonable choice for web pages. Final order for the three pages: Glimmer first
on all three, Qwen4 second, NemoChonk last.
(Corrected 2026-12-19: an earlier version of this entry swapped the landing result.)

Gemma 4 was run with thinking on: the saved reasoning text is the same size in every run,
including the ones set to "thinking on" with `enable_thinking` and `--reasoning on`, so
this build thinks by default. A run with thinking off was not made.

#### Round 3 (blind, five models, one attempt per prompt)

Rankings by the owner, best first:

| Page | 1st | 2nd | 3rd | 4th | 5th |
|---|---|---|---|---|---|
| Landing | Muse-Glimmer | Qwen4 | Gemma 4 26B | GLM-4.7-Flash | gpt-oss 120B |
| Lantern (game) | Muse-Glimmer | Qwen4 | gpt-oss 120B | GLM-4.7-Flash | Gemma 4 26B |
| Orrery (3D) | Muse-Glimmer | Qwen4 | Gemma 4 26B | gpt-oss 120B | GLM-4.7-Flash |

Points (5 for first to 1 for fifth): Glimmer 15, Qwen4 12, Gemma 7, gpt-oss 6, GLM 5.
Glimmer won all three again and Qwen4 was second on all three.

Notes from the owner: in the lantern game the main character of GLM and gpt-oss was a
black blob, and Gemma's game threw a script error (the automatic check had found it
too). Orrery: Qwen4's textures were fine but its speed needed adjusting; Gemma's speed also
needed adjusting and its sun was dark grey; gpt-oss had poor stars and dark planets without texture; GLM's
orbits did not match its rings and its planets were dark with wrong colours, though its
information card was good. gpt-oss took 8 to 9 minutes per page (25 tok/s), GLM about 2
minutes, Gemma about 1.5, Qwen4 85 to 148 s.

Gemma 4 26B Pi file tasks: 0/2 in two CUDA + Vulkan runs. In the repeat it wrote 45 for 88 and 66 for 109 into the file straight away, without working them out (the first run also wrote a wrong total). The one Vulkan run that passed had a wrong first write (72) that it noticed and corrected. So the weakness is arithmetic done without a check, not the backend.

### Qwen-Image 2512 Q8_0 (Unsloth GGUF, Apache-2.0, commercial use allowed)

Downloaded 2026-12-20 with pinned revisions and no token; each sha256 matches the one
Hugging Face lists. Run through `sd-server` with `--cfg-scale 2.5 --steps 30
--sampling-method euler --flow-shift 3 --offload-to-cpu`.

| File | Repo revision | Size (bytes) | sha256 |
|---|---|---|---|
| qwen-image-2512-Q8_0.gguf | `899597deea5b` (unsloth/Qwen-Image-2512-GGUF) | 22,354,590,240 | `be8144b3c6983dec6c6c3fe8c383d41ce92ed0bf40f288ebb8fd403d02cdab76` |
| Qwen2.5-VL-7B-Instruct-Q8_0.gguf (text encoder) | `68bb8bc4b7df` (unsloth/Qwen2.5-VL-7B-Instruct-GGUF, Apache-2.0) | 8,098,524,032 | `ee770c700d7429cc6f0c74d6c7ab3c063bf521312fc36e80776d1d79bc9fa4ad` |
| qwen_image_vae.safetensors | `1f12b17be14c` (Comfy-Org/Qwen-Image, Apache-2.0) | 253,806,246 | `a70580f0213e67967ee9c95f05bb400e8fb08307e017a924bf3441223e023d1f` |

Licence category: `commercial`.

### Image tests, round 1 (2026-12-20, blind, one picture per prompt, 1024x1024, seed 42)

Six prompts (portrait, product, landscape, sign text, hands with a watch, sprite sheet),
three models, ranked by the owner before the key was read.

| Prompt | 1st | 2nd | 3rd | Owner's note |
|---|---|---|---|---|
| Hands | ideogram-4.6-dev | qwen-image-2512 | flux2-klein-4b | all three good |
| Landscape | qwen-image-2512 | flux2-klein-4b | ideogram-4.6-dev | all three good |
| Portrait | qwen-image-2512 | ideogram-4.6-dev | flux2-klein-4b | all three good; the skin texture was too strong |
| Product | qwen-image-2512 | flux2-klein-4b | ideogram-4.6-dev | all good; the last two very similar |
| Sign text | qwen-image-2512 | ideogram-4.6-dev | flux2-klein-4b | no model's text was readable |
| Sprite sheet | flux2-klein-4b or qwen-image-2512 (not separated) | | ideogram-4.6-dev | ideogram did not follow the prompt |

Qwen-Image 2512 was first on four of six and tied first on one. Time per picture after
loading: flux2-klein-4b about 4 s, ideogram-4.6-dev about 16 s, qwen-image-2512 90 to 123 s
(Q8, 30 steps, weights streamed from RAM). One attempt per prompt, so a signal and not a
ranking. None of the three rendered the sign text.

### Qwen-Image 2512 variants and Qwen-Image 2.1 family (2026-12-20)

Downloaded with pinned revisions and no token; every sha256 was computed after the
download and matches the one Hugging Face lists.

| File | Repo revision | Size (bytes) | sha256 | Licence category |
|---|---|---|---|---|
| qwen-image-2512-Q4_K_M.gguf | `899597deea5b` (unsloth/Qwen-Image-2512-GGUF) | 13,299,575,328 | `134aa66a4cb27b46e7528486a37d87736a03e48cea6ba88e5de2068543ec6bcc` | commercial (Apache-2.0) |
| qwen-image-2512-Q6_K.gguf | `899597deea5b` (same repo) | 17,948,936,736 | `05f541bf5c61590fe59cc0e9d9dfa7f75fa8042ab1ff47f22323f782e056d3d9` | commercial (Apache-2.0) |
| Qwen-Image-2512-Lightning-4steps-V1.0-bf16.safetensors | `4609161e308c` (lightx2v/Qwen-Image-2512-Lightning) | 849,608,296 | `de0d236e54ecf2c43b32447d13478c6eae0d361b1fed48c69675b084fa240d87` | commercial (Apache-2.0) |
| Qwen-Image-2512-Lightning-8steps-V1.0-bf16.safetensors | `4609161e308c` (same repo) | 849,608,296 | `b48fb1a8edd939354579c1cf0b403c92f28879b32dddbaaa91b9d424bfc72081` | commercial (Apache-2.0) |
| qwen-image-2.1-Q8_0.gguf | `2c31ccd392b3` (unsloth/Qwen-Image-2.1-GGUF) | 7,640,860,384 | `c0ed4b2ffd56cbe9c3df1e4a4098045256484ebe94ba5a7e4338d35ec046baa5` | research-personal |
| qwen-image-2.1-turbo-Q8_0.gguf | `bd53e520a644` (unsloth/Qwen-Image-2.1-Turbo-GGUF) | 7,640,860,480 | `399d2ddc3636f36456e2f5bfa57187da4e38721bc046430317f42a9eab5b1712` | research-personal |
| qwen_image_2.1_vae_bf16.safetensors | `aacf31a6d48e` (Comfy-Org/Qwen-Image-2.1) | 675,509,688 | `bb21f7473051e1ac368515dd3f2e15cd44d7a11748ee8823e1ddca3e4876b7c9` | research-personal |
| qwen-image-2.1-step90000-Q8_0.gguf (Omni) | `79d823a99465` (chatrlabs/Qwen-Image-2.1-Uncensored-Omni-Quantized) | 7,687,183,136 | `58ab4d7baaa58ad7bdda18e6aafc22eebce1f494932d08c34667b88ab4fee5ca` | research-personal |
| chatrlabs-omni-turbo-4step-fp32.safetensors (Omni 4-step LoRA, not tested) | `79d823a99465` (same repo) | 671,148,320 | `9d46f2cfcf01d6980017b72e2ea11ab6ca937cd9495cb9185665e352fba543fc` | research-personal |

Qwen-Image 2.1, 2.1 Turbo and Omni are under the Qwen Research License, which allows
"research or evaluation purposes only". Qwen-Image 3.0: no open release found.

The Lightning LoRAs name their layers without the `diffusion_model.` prefix that
Inferix requires, so they were rejected (HTTP 400). Prefixing every tensor name (header
rewrite only, 2160 tensors) fixed it, and `sd-server` then applied them.

Speed (1024x1024, seed 42, 16 GB card, weights streamed from RAM, after loading):

| Variant | Settings | Seconds per picture |
|---|---|---|
| qwen-image-2512 Q8_0 (baseline) | 30 steps, cfg 2.5 | 90 to 123 |
| 2512 Q8_0, 20 steps | 20 steps | 61 to 66 |
| 2512 Q4_K_M | 30 steps | 67 to 68 (first request timed out during the cold load) |
| 2512 Q6_K | 30 steps | 85 to 95 |
| 2512 Q8_0, flash attention | `--attn-type off,diffusion=flash` | 88 to 92 (no gain) |
| 2512 + Lightning 4-step LoRA | 4 steps, cfg 1 | 24 to 35 |
| 2512 + Lightning 8-step LoRA | 8 steps, cfg 1 | 30 to 38 |
| qwen-image-2.1 Q8_0 | 30 steps, cfg 6 | 44 to 46 |
| qwen-image-2.1 Omni Q8_0 | 30 steps, cfg 6 | 42 |
| qwen-image-2.1 Turbo Q8_0 | 8 steps, cfg 1, `--sigmas qwen-image-2.1-turbo` | 7.8 |

### Image tests, round 2 (2026-12-20, blind, seven models per prompt, same prompts and seed)

Models: qwen-image-2512, 2512 + Lightning 8-step, qwen-image-2.1, 2.1 Turbo, 2.1 Omni,
flux2-klein-4b, ideogram-4.6-dev. Rated good or not by the owner before the key was read.

| Prompt | Good | Problems |
|---|---|---|
| Hands | 2512 + Lightning 8, 2.1 Turbo (both drew one hand) | flux (colour, extra fingers), Omni, 2512 and ideogram (extra fingers), 2.1 (picture incomplete) |
| Landscape | flux, ideogram, 2512, 2.1 Turbo | 2.1 and Omni (river lighting), 2512 + Lightning (fake looking) |
| Portrait | ideogram, Omni, 2.1 Turbo, flux | 2512 (slightly fake), 2512 + Lightning (fake), 2.1 (knit texture on the face) |
| Product | all good; 2512 + Lightning, 2.1 Turbo, 2512 a little better | none |
| Sign text | 2.1 Turbo, 2.1, Omni, 2512, ideogram | 2512 + Lightning (a little unrealistic), flux (wrong words, badly aligned) |
| Sprite sheet | none; 2.1 "in a pinch" | all seven wrong; ideogram did not follow the prompt |

2.1 Turbo was good on five of six at 7.8 s a picture, so it is the best speed and
quality pick for `research-personal` use. For commercial use the pick is 2512 (Apache-2.0),
with Flux 2 Klein as the fast one. One picture per prompt per model, so a signal and not a
ranking. Nothing passes the sprite sheet in one shot; sprite sheets need a LoRA or a
slice-and-clean step after generation (see the phase 43 plan).

Edit tests, first probe (recolour a mug to red through `/v1/images/edits`): flux2-klein-4b
and ideogram-4.6-dev both changed only the colour and kept shape, handle, background and
shadow. The full edit and text sets are still to be recorded.

### Edit and text tests (2026-12-20, blind, read by the owner)

Edits go through `/v1/images/edits` with one reference picture, 1024x1024, run only on
flux2-klein-4b (about 5 s an edit) and ideogram-4.6-dev (about 15 s). The Qwen models were
not tested on edits in this first round; they were added in the second round below.
Ideogram's own editing pipeline (pixel restore, layout, multi-reference) is not in `sd-server`,
so this tests it as an ordinary reference-image edit at 12 steps.

| Edit | Better | Owner's note |
|---|---|---|
| Add a cabin | flux2-klein-4b | ideogram's roof did not look real |
| Recolour the mug | flux2-klein-4b | better blend; ideogram second |
| Remove the rocks | flux2-klein-4b | ideogram removed nothing |
| Change sign words | tie | both did well |
| Chain, step 1 red | flux2-klein-4b | ideogram coloured the inside of the mug white |
| Chain, step 2 saucer | flux2-klein-4b | both added it; flux slightly better |
| Chain, step 3 steam | tie | flux too much steam, ideogram a bit too faint |
| Chain, step 4 blue background | flux2-klein-4b | both fine; ideogram slightly lighter |
| Chain, step 5 word on mug | flux2-klein-4b | more realistic, with reflections |

Flux 2 Klein beat Ideogram on 6 of 9 edits and tied 2. The claim that Ideogram is the
better editing model did not show up in this build. It may need its own pipeline.

Text with exact words (four prompts, five models):

| Model | Result |
|---|---|
| qwen-image-2512 | best: nailed the chalkboard menu, spelled everything right; second on the concert poster |
| qwen-image-2.1 Turbo | spelled everything right; chalkboard could pass as real; best concert poster (two lines plus a singer) |
| ideogram-4.6-dev | spelled everything right; chalkboard and concert picture looked fake or did not make sense |
| qwen-image-2.1 | spelled everything right; chalkboard a bit fake; piano player far from the piano |
| flux2-klein-4b | worst: FIR for FRI on the street sign, "Grilled Cheese" misspelled, JAZZ misspelled |

Short titles were written correctly by all five. Sign text and exact words: use the Qwen
models, not Flux 2 Klein. Flux 2 Klein VAE swap (MOSSFET) is recorded separately once ranked.
The owner reports MOSSFET does not work with Qwen-Image or Krea 2 (different latent space).

### MOSSFET test (2026-12-20, blind, stock FLUX.2 VAE against `mossfet_v2_pruned`, same prompts and seed 42)

Each pair is the same picture from the same model; only the VAE changed. Owner's pick for
the sharper one:

| Prompt | Flux 2 Klein | Ideogram 4.6 dev |
|---|---|---|
| Hands | no difference noted | no difference noted |
| Landscape | MOSSFET sharper | MOSSFET sharper |
| Portrait | MOSSFET sharper and more realistic | MOSSFET sharper |
| Product | stock sharper (hard to tell in the cups) | MOSSFET sharper |
| Sign text | MOSSFET sharper | MOSSFET sharper |
| Sprite sheet | MOSSFET sharper | MOSSFET sharper |

MOSSFET was sharper in 9 of 12 pairs, the stock VAE in 1, and 2 showed no difference.
Nothing it changed was a correctness problem: the hands still had extra fingers, Flux still
misspelled "Fresh Bread", and the sprite sheet was still wrong. So it is a free detail gain
for FLUX.2-latent models, not a fix for composition or text. Adopt for Flux 2 Klein and
Ideogram, keeping the stock VAE as the fallback.

### Edit tests, round 2 (2026-12-20, blind, four models, same nine edits)

Qwen-Image 2.1 Turbo and Qwen-Image 2.1 added, using a vision file for the Qwen3-VL 8B text
encoder: `mmproj-F16.gguf` from unsloth/Qwen3-VL-8B-Instruct-GGUF (Apache-2.0), revision
`b93a7ee71375`, 1,159,030,336 bytes, sha256
`d406d03ebabefdef86a2c86bf0c1b65f9e046f7a81c218f25de4931b46a07fc4`, passed as `--llm_vision`.
Speed per edit after loading: flux2-klein-4b about 5 s, qwen-image-2.1 Turbo about 11 s,
ideogram-4.6-dev about 15 s, qwen-image-2.1 about 58 s.

| Edit | 1st | 2nd | 3rd | 4th | Owner's note |
|---|---|---|---|---|---|
| Add a cabin | flux | 2.1 Turbo | ideogram | 2.1 | 2.1 "incredibly fake, lighting way off"; ideogram's roof not real |
| Recolour | all good | | | | hard to pick |
| Remove rocks | 2.1 Turbo | flux | 2.1 | ideogram | flux left some rocks; 2.1 smoothed the water; ideogram changed nothing |
| Change sign words | ideogram | flux | 2.1 Turbo | 2.1 | 2.1 changed the wood texture |
| Chain 1 red | all good | | | | ideogram left the inside white |
| Chain 2 saucer | 2.1 | 2.1 Turbo | flux | ideogram | all added it |
| Chain 3 steam | 2.1 Turbo | flux | ideogram, 2.1 (tied) | | last two not realistic |
| Chain 4 blue | 2.1 Turbo | ideogram, flux (tied) | | 2.1 | 2.1 made the picture and cup darker |
| Chain 5 word | flux | 2.1 Turbo | ideogram | 2.1 | owner later placed Turbo above ideogram; 2.1's cup darker, likely carried over from step 4 |

Average rank score (4 for first to 1 for last): qwen-image-2.1 Turbo 3.3, flux2-klein-4b 3.1,
ideogram-4.6-dev 2.0, qwen-image-2.1 1.6. Over both edit rounds the
Ideogram editing claim did not hold in this build. Pick flux2-klein-4b for commercial
editing (Apache-2.0, fastest) and qwen-image-2.1 Turbo for research-personal editing (slightly
better, about twice the time). One picture per edit per model, so a signal and not a ranking.

### Music tests, round 1 (2026-12-20, blind, four prompts, 30 s tracks, seed 42, read by the owner)

Prompts: calm solo piano; dark dungeon ambience; upbeat medieval tavern folk; epic orchestral
boss battle. Same prompt and seed for every model; each track was generated through
`/v1/audio/music`.

| Prompt | 1st | 2nd | 3rd | 4th | Owner's note |
|---|---|---|---|---|---|
| Piano | ace-step-xl | ace-step | stable-audio-open | musicgen | musicgen had more than piano in it; levels need control |
| Dungeon | musicgen | stable-audio-open | ace-step-xl | ace-step | xl a little angelic; ace-step more basic |
| Tavern | ace-step, ace-step-xl (tied) | | musicgen | stable-audio-open | stable: musicians out of sync; levels need control |
| Boss | musicgen | ace-step | ace-step-xl | stable-audio-open | stable: out of sync for parts |

Score (4 for first to 1 for last, ties shared, out of 16): ace-step-xl 11.5, musicgen 11,
ace-step 10.5, stable-audio-open 7. For commercial use, ace-step-xl (MIT); musicgen's
CC BY-NC weights are for personal use. The ACE-Step tracks peak at digital full scale, so
normalise the level after generating. One track per prompt per model: a signal.
Time per 30 s track after loading: ace-step and ace-step-xl and stable-audio-open about 12 s,
musicgen about 51 s.

### Sound-effect tests, round 1 (2026-12-20, blind, five prompts, 5 s clips, seed 42, read by the owner)

Prompts: footsteps on gravel; a heavy wooden door creaking open; a sword striking a metal
shield; rain on a tin roof; a magic spell charging up. Through `/v1/audio/sfx`.

| Prompt | Better | Owner's note |
|---|---|---|
| Gravel | stable-audio-open | moss sounded like a door |
| Door | stable-audio-open | moss was very short and sounded like space |
| Sword | stable-audio-open | moss sounded like a bell |
| Rain | stable-audio-open | moss sounded like a tape machine |
| Spell | stable-audio-open | its clip sounded reversed; the moss clip was almost silent (peak about 0.5% of full scale) |

Stable Audio Open (Stability AI Community License, revenue limit) won all five. MOSS-SoundEffect
v2 (Apache-2.0) was not usable on these prompts at 50 steps. One clip per prompt per model,
and MOSS may need different settings; a signal and not a verdict. Time per clip after
loading: stable-audio-open about 9 s, moss about 7 s.

### MiniMax-H3-Image Q4_K_XL (Unsloth GGUF, MiniMax-H3-Image Community License)

Downloaded 2026-12-20 with pinned revisions and no token; each sha256 matches the one
Hugging Face lists. Run through `sd-server` with `--cfg-scale 1 --steps 6 --sampling-method
euler --sigmas minimax-h3-image --rng cpu --backend cuda0 --offload-to-cpu`. The text
encoder is the one MiniMax-H3 (video) already uses.

| File | Repo revision | Size (bytes) | sha256 |
|---|---|---|---|
| minimax_h3_image_pruned-UD-Q4_K_XL.gguf | `0d25c7349e00` (unsloth/MiniMax-H3-Image-GGUF) | 13,607,428,832 | `90616d8cef7d4c234485c17ba63db85db1cbe38f50400e66e704060c2494ffdd` |
| vae/diffusion_pytorch_model.safetensors | `8ced60068623` (MiniMaxAI/MiniMax-H3-Image) | 2,336,964,672 | `a7c8bb1e181865e7cf87c29d3d6bc728d944ce4862b92d0e1cbdcc36b3b180b2` |
| LICENSE (18,200 bytes) and NOTICE (2,082 bytes), saved beside the model | `0d25c7349e00` | | |

Licence category: `conditional`. The licence covers use worldwide **except the European Union,
the United Kingdom, the Republic of Korea and the United States**; use or distribution of the
model or its outputs there is not authorised. Written authorization from MiniMax is needed above
US$1 million of annualised revenue or for hosted services, and commercial products must display
"MiniMax-H3-Image". The owner holds the licence for the MiniMax H3 video model and applied for the
image model on 2026-12-20 (approval not yet confirmed).

Image tests, round 3 (blind, six prompts, five models, 1024x1024, seed 42, read by the owner):

| Prompt | Result |
|---|---|
| Hands | qwen-image-2.1 Turbo best (one hand); ideogram, flux and qwen-image-2512 tied (extra fingers); minimax-h3-image worst (two hands, poor quality, messy clock numbers) |
| Landscape | minimax-h3-image, qwen-image-2512, flux, ideogram, qwen-image-2.1 Turbo last |
| Portrait | qwen-image-2512, qwen-image-2.1 Turbo, minimax-h3-image, ideogram, flux last |
| Product | all similar; flux last |
| Sign text | all good except flux (spelling) |
| Sprite sheet | all flawed; ideogram worst, minimax-h3-image second worst (16 sprites, not a knight, all one direction) |

Score out of 30 (5 for first to 1 for last, ties shared): qwen-image-2512 23, qwen-image-2.1
Turbo 21, minimax-h3-image 18, ideogram-mossfet 15, flux2-klein-mossfet 13. minimax-h3-image takes
about 21 s a picture after loading (326 s for the first, with the 32B text encoder). Best
landscape, weak hands and sprites: a mid-pack option, not a first choice. One picture per
prompt per model: a signal.

### SAM 3 (Meta, segmentation; Part A of phase 42; spiked 2026-12-20)

- Installed copy of the Hugging Face model, used with `transformers` 5.20.2; the repository
  revision was not recorded when it was installed. `model.safetensors` 3,439,938,512 bytes,
  sha256 `6d06f0a5f84e435071fe6603e61d0b4cc7b40e0d39d487cfd4d67d8cc11cc14a`.
- Licence: Meta SAM License (19 November 2025): commercial use allowed, no revenue limit,
  field-of-use limits (ITAR, military or warfare, nuclear, espionage, weapons), the licence text
  goes with any copy of the weights. Category `conditional`. Not copied into this repository.
- Prompts: a name, a box or a click (a second model class from the same weights, so no SAM 2.1 is
  needed). Memory 3.1 GiB (name and box) or 1.9 GiB (click) in half precision on the 16 GB card;
  about 0.15 s a mask once loaded, 3 to 63 s to load.
- Quality on three pictures: box and name masks agree at 0.98 to 1.00 overlap; a click gives the
  part under it (the harness strap on a dog) and not always the whole object. Details in
  `docs/plan-phase-42-segmentation-and-notes.md`.

## SoundFonts for note editing (`/v1/audio/notes`)

The first three are General MIDI SoundFonts (`.sf2`) read by `tinysoundfont`; a request names one with
`soundfont`. Preset counts are from each file's own preset list (`GET /v1/audio/notes/instruments`).

| Name in config | File | Presets (base, variations, drum kits) | Licence |
|---|---|---|---|
| `default` | GeneralUser GS | 287 (128, 146, 13) | Free for your own music, private or commercial; its samples carry their own rights (see the licence file that comes with it) |
| `fluid` | FluidR3_GM | 189 (128, 30, 31) | MIT (Frank Wen, 2000 to 2002) |
| `musescore` | MuseScore_General 0.2 (`.sf2`, 215,614,036 bytes) | 309 (128, 144, 37) | MIT, from FluidR3; the copyright notices in its licence file must go with any copy |
| `neoretro` | NeoRetroFont2026 (`.sf2`, 9,662,592 bytes) | 12 (all in bank 0, no kits) | CC0 1.0 (public domain) |
| `neoretro-nostalgic` | NeoRetroFont2026, Nostalgic Edition (4,036,900 bytes) | 4 (bank 0) | CC0 1.0 (public domain) |

- MuseScore General source: `ftp.osuosl.org/pub/musescore/soundfont/MuseScore_General/`, SHA-256
  `ee51d2c4b1525e70f19a45909c4fd7a2e26d91d115fa89dbf5a6bc413d8b9bf3`. Added 2026-12-23. It is the
  FluidR3 set with 66 expressive "Expr." variants in bank 17 (organs, strings, brass, leads) and
  more drum kits. It adds orchestral and acoustic detail, not electronic sounds.
- NeoRetroFont2026 source: GitHub `NeoSoundFonts/NeoRetroFont2026` (repository licence CC0 1.0;
  its README says only CC0 samples were imported: FreePats, VCSL, patch recreations). Added
  2026-12-23 (both files checked against the repository's file hashes, SHA-256
  `0f7089d638a29295a99943c192aea2fa7c0c5fb2d48b52b693390cd169c7cb90` and
  `34e0a1df235f7bb0d9a287991770a2c7878ffc054cb0c81ef7359b13cea43701`). **They are small add-ons, not
  GM sets**: Synth Bass 1 and 2, Synth Brass 1 and 2, Brassy Lead, Fingered and Slap Bass 2, Dance
  Organ, VCSL Dance Piano, Student Years Grand, L-50 Piano and Honky Tonk (the Nostalgic Edition has
  only Synth Bass 1, Synth Brass 1, Dance Piano and Student Years Grand, with built-in reverb and a
  lo-fi filter). Name a preset the font lacks and the request is refused with a 400. Rendered through
  the notes endpoint; the output is quiet (peaks 0.05 to 0.2), so raise the level. Work in progress
  upstream. Looked at and not taken: RetroFont2026 (the non-CC0 version) uses Yamaha and Korg
  samples ("Non-free" on Musical Artifacts); PureSynth is CC BY 3.0 (attribution needed) and was
  skipped; Roland, Korg and Xpand! sample packs are "Non-free".
- **Electronic sounds** in all three are General MIDI synth leads, pads, basses and effects, plus
  the 808/909, electronic and dance kits. They sound dated. Modern supersaws, wobble basses and
  big risers are not there.
- **Looked at and not taken (2026-12-23):** Elf's Ultimate Synth Pad Pack (Polyphone; licence
  "give credit", built "with a lot of free soundbanks" so the samples' own terms are unknown, and
  the download needs a Polyphone account); HammerSound's TR-808 kit (no licence text, Roland
  drum-machine samples; we already have 808/909 and TR-808 kits). Revisit if a pack states a
  permissive licence for its samples.
- **Polyphone's commercial-use list, Synthesizers category (read 2026-12-23, 51 entries):** the site's
  "public domain" and "give credit" (a Creative Commons attribution licence) are what the uploader
  chose; Polyphone does not check where the samples came from, and a download needs a Polyphone
  sign-in. Worth a second look: Nero's **Sawtooths** (442 kB), **Pulse** (56 pulse-width
  oscillators, 2 MB) and **Desmos** (generated tones), all "give credit" and made from synthesis, so no
  third-party samples, but bare waveforms rather than finished presets; **Various Synths** (rkhive,
  public domain, 2.3 MB: Trance Shock, Space Sweep, Polysynth and more, though a commenter says it
  holds little); **Za Easy Donk Bass** (public domain, a hardbass donk bass). Not taken: Yooreek
  (one game sample), and the Casio, Nokia, Commodore 64 and game-music sets, whose samples come from
  copyrighted devices or games whatever the label says. Nothing was downloaded.

## ACE-Step models for music (`O:` music models folder)

Source: `Serveurperso/ACE-Step-1.5-GGUF` at revision `666ac70204440867d8c01ba4b119cc79c95b370a`
(MIT). In use: `acestep-v15-xl-turbo-Q8_0.gguf` (new tracks, repaint, restyle),
`acestep-v15-xl-base-Q8_0.gguf` (`add` and `accompany`, 5,305,828,704 bytes), the standard turbo
model, the 4B planner `acestep-5Hz-lm-4B-Q8_0.gguf` and the VAE.

- `acestep-v15-xl-base-BF16.gguf`, 9,978,530,784 bytes, SHA-256
  `3ebd8e3ff0951dfe9f424a7f7a8e829f05875669b5939bde5c16cf09a940d982` (from `CC-TM/ACE-Step-1.5-GGUF`, the same
  files as above). **Tested and not kept:** it gave the same results as the Q8 base for `lego` and
  `complete`, so the Q8 file stays. A lone voice fails with either; real music works (`docs/music-tempo-test.md`).
- `acestep-5Hz-lm-1.7B-Q8_0.gguf`, 1,975,837,568 bytes, SHA-256
  `726f99a82f050b32ebc5c5e36acaa9d7acd06bfe5e579a62b00e0d0d6d0b7ec6`. Added 2026-12-23, verified
  against Hugging Face (same repository and revision, MIT). **In use** as `planner: 1.7b`: the smaller
  planner, 2.9 s against 4.8 s, with a wider spread of tempos (`docs/music-tempo-test.md`).
- `acestep-v15-xl-sft-Q8_0.gguf`, 5,305,828,704 bytes, SHA-256
  `d7b06fadab214375ef5ebcfa44bf4a10489ea364b119f5b9ecbcd870408bdab9`. Added 2026-12-23, verified
  against Hugging Face. **In use** as model `ace-step-xl-sft` (phase 51) for new tracks: same tempo as
  turbo, listening says it sits higher in frequency and turbo lower, both clear. It does not make a
  repaint follow the prompt (`docs/music-tempo-test.md`). Rendered with 50 steps, guidance 4.0.

Output format (phase 52): tracks are 48 kHz stereo; 16-bit WAV by default with the peak at 0 dBFS
(measured). `bit_depth` 24 or 32 (float) and `peak_dbfs` change that; see the README, "File quality".

