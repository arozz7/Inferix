# Optimization history

Every speed or memory technique we have tried with `llama-server`, what it did, and on
which model. Read it before tuning a model, and add to it after every experiment,
**including the ones that failed**. A failed attempt on one model is a hint, not a ruling:
models respond differently to the same setting (the two-card split sped up one model and
slowed another). New llama.cpp builds, drivers and ideas also change old answers, so each
row names the build and the date it was measured.

Models and file checksums: [model-registry.md](model-registry.md). How the tests work:
[testing.md](testing.md).

Hardware for every row unless stated: RTX 4070 Ti Super (16 GB, `Vulkan0`) and Arc Pro B70
(32 GB, `Vulkan1`), Vulkan builds of llama.cpp. "Both cards" means
`--device Vulkan0,Vulkan1 --tensor-split 1,2.6`. Most rows are one run each, so treat a
gap of a few percent as noise.

**Verdict:** *adopted* (in the live config or a profile), *model-specific* (helps some
models, hurts others), *rejected*, *untested* (idea only).

## Tried

| Technique | Model, build, date | Result | Verdict |
|---|---|---|---|
| Newer llama.cpp build | any, b10488 to b12774, 2026-11-27 | Vulkan prompt reading about 71% faster, reply speed flat | adopted |
| Newer llama.cpp build | Muse-Glimmer, b12995 to b13489, 2026-12-19 | no change: 29.0 to 29.4 tok/s short replies, reading 826 to 797 tok/s at 98K | no gain; b13489 needed only for Glimmer vision |
| SYCL backend instead of Vulkan | Qwen3.8-27B, b12359 and b12774, 2026-11-27/28 | prompt reading about a third of Vulkan (312 against 829 tok/s at 16K), same reply speed | rejected |
| Split across both cards | Qwen3.8-27B Q6_K_M, b12774, 2026-11-28 | 125K read 260 s to 175 s (512 to 784 tok/s); makes 256K practical | adopted |
| Split across both cards | Inkling 2 Mini, b12774, 2026-11-28 | slower: 182 tok/s reading and 10.4 reply against 560 and 35.7 on the B70 alone | model-specific: rejected for this model |
| Split across both cards | Granite 4.2 8B Q6_K and BF16, b12774, 2026-11-30 | Q6_K fine (read 168 s, 15.0 tok/s at depth); BF16 slow (6.2 tok/s at depth) | Q6_K adopted, BF16 rejected |
| Split across both cards | Muse-Glimmer, b13489, 2026-12-19 | see [model-registry.md](model-registry.md) | pending |
| `--ubatch-size 256` | Inkling 2 Mini, b12774, 2026-11-27 | at 512 prompt reading collapsed near 87K tokens (probable cause: the B70's 4 GiB buffer limit); at 256 the 125K prompt finished at 228 tok/s | adopted for Inkling |
| `--ubatch-size` 128 with q8_0 KV | Inkling 2 Mini, 256K, 2026-11-27 | 70 tok/s reading, 6.7 tok/s at depth, a second slowdown after 210K | rejected |
| KV cache q8_0 to fit 256K on one card | Qwen3.8-27B, B70 alone, 2026-11-28 | loaded, then ran out of GPU memory and stalled at 172K | rejected (use both cards) |
| KV cache q8_0 | Granite 4.2 8B at 256K, 2026-11-30 | 7,017 s to read 256K, 1.9 tok/s at depth; cause not established | rejected |
| Prompt cache `--cache-ram 32768` | Qwen3.8-27B, both cards, 2026-11-28 | returning to a long prompt after another request: restore in 10 to 20 s instead of a full re-read (default 8 GB skips these states) | adopted |
| `--no-reasoning-preserve` | Granite, LFM3, 32K probe, 2026-11-30 | follow-up requests reuse the prompt cache | model-specific |
| Draft decoding (`--spec-type draft-mtp`, length 2, p-min 0.75) | Qwen3.8-27B, both cards, 128K, 2026-11-30 | short replies 20.6 to 31.1 tok/s (+50%); prompt reading 985 to 817 tok/s (-17%); no memory left at 256K | adopted as a 128K profile; not in the default 256K config |
| MoE experts on the CPU (`--n-cpu-moe 27 --no-op-offload`) | Flash-Next IQ3_XXS 3-bit, B70, 2026-11-28 | 16K prompt 96.8 tok/s, replies 17.8 tok/s; 125K first read estimated at 21 minutes | rejected for 128K agents |
| More CPU threads for prompt reading | Flash-Next, 2026-11-28 | threads-batch 16 and 28 were slower (87 and 85 against 97 tok/s) | rejected |
| `-ot per_layer_token_embd=CPU`, `--load-mode mmap`, `--lazy-mode on` | Qwen4-35B-A3B Q6_K, both cards | in the live config; the gain was not measured separately | adopted, effect not isolated |
| Reasoning effort `low` or `high`, `--reasoning-budget 8192` | Qwen4 and Muse-Glimmer, 2026-12 | effort changes reply time a lot (all four prompts took 10.8 minutes at low on Qwen4, 20.1 at high on Glimmer) while both scored 40/40 | adopted: low for Qwen4 |
| Vision projector on the CPU (`--no-mmproj-offload`) | Muse-Glimmer vision, b13489, 2026-12-18 | the projector on Vulkan produced garbage ("RRRR…") and an error; on the CPU it answers correctly at about 30 s per image | model-specific workaround |
| Vision projector on the CUDA build (`--device CUDA0,Vulkan1`, Q8_0 projector) | Muse-Glimmer vision, b13489, 2026-12-20 | works on the GPU: traceback screenshot read exactly; image reading 6.7 s against 20.5 s on the CPU; replies about 30 tok/s | adopted for the `Muse-Glimmer-vision` entry; the Vulkan fault is specific to the Vulkan backend |
| Vision projector on the CUDA + Vulkan mix (ubatch 1024) | Qwen4-35B-A3B Q6_K, b13489, 2026-12-20 | the traceback screenshot was read correctly twice, 5 to 11 s a request | adopted: Qwen4 moved to the CUDA mix with its projector |
| Models on the fast SSD, not the hard disk | Qwen3.8-27B, Inkling, 2026-11-28; confirmed again 2026-12-19 | cold load 260 to 280 s from the hard disk, 25 to 39 s when cached; Muse-Glimmer (15.7 GB) loads in 33 to 41 s from the SSD | adopted: keep model files on the SSD |
| Reboot to free the desktop manager's GPU memory | Qwen3.8-27B at 256K, 2026-11-30 | the NVIDIA card had run at half speed with about 1 GiB spilled to system memory; after a reboot 21.0 tok/s | operational check: see the speed probe in the notes |
| CUDA for the NVIDIA card, Vulkan for the Arc card, in one server (`--device CUDA0,Vulkan1`; the CUDA folder gets `ggml-vulkan.dll` copied from the same build) | NemoChonk Q4_K_XL, 192K context, b13489, 2026-12-19 | 8K prompt read 77 to 306 tok/s (about 4x) and replies 28 to 32 tok/s; a 58K prompt read at 325 tok/s, against 79 tok/s at 98K before. Load 204 s to 64 s | adopted for NemoChonk; to test on other models |
| CUDA on the NVIDIA card alone, most of NemoChonk in system RAM | NemoChonk, b13489, 2026-12-19 | read 303 tok/s, replies 23 tok/s, load 13 s | the reading gain comes from CUDA on the NVIDIA card, not from the Arc card |
| `--ubatch-size` 1024 with CUDA + Vulkan | NemoChonk, b13489, 2026-12-19 | read 398 tok/s (+30% over 512), replies 29.9 against 32 | adopted for reading-heavy work |
| `--ubatch-size` 2048 with Vulkan on the Arc card | NemoChonk, b13489, 2026-12-19 | the server crashes on a Vulkan work-group-count assertion, with or without CUDA | rejected; candidate llama.cpp fix |
| MTP drafting with the repo's `mtp-...-Q8_0.gguf` | NemoChonk, CUDA + Vulkan, b13489, 2026-12-19 | only 25% of drafted tokens accepted; replies 10.5 tok/s against 32, reading 260 against 306 | rejected |
| CUDA + Vulkan mix, ubatch 1024, tensor split 1.0:2.6 | Qwen4-35B-A3B Q6_K (MoE), 192K, b13489, 2026-12-19 | reading 1,105 to 1,978 tok/s at 188K (+79%, 180 s to 107 s) and 1,501 to 2,198 at 98K; replies 45.9 to 50.5 (+10%); load 46 to 48 s; recall 3/3, Pi 2/2 | win; candidate for the live default (config not changed) |
| CUDA + Vulkan mix, ubatch 1024, tensor split 1.0:2.6 | Muse-Glimmer-1.5-30B Q4_K_XL (dense), 192K, b13489, 2026-12-19 | reading 1,098 to 1,108 at 188K (+1%) and 1,241 to 1,317 at 98K (+6%); replies unchanged (19.4 to 19.8); load 41 to 72 s | no gain; not worth the longer load |
| CUDA + Vulkan mix, ubatch 1024, tensor split 1.0:2.6 | Qwen3.8-27B Q6_K_M (dense), 192K, b13489, 2026-12-19 | reading 634 to 662 at 188K (+4%), 850 to 887 at 98K (+4%); replies 12.2 to 12.8; load 2 s (cached) to 111 s | no gain |
| CUDA + Vulkan mix, ubatch 512, tensor split 1.0:2.6 | Inkling-2-Mini Q4_K_XL, 192K, b13489, 2026-12-19 | CUDA out-of-memory on every load; sweep stopped after about an hour of retries | failed; the NVIDIA card gets too much with this split. Retry with a smaller share on CUDA0, if wanted |
| CUDA + Vulkan mix, ubatch 1024, split 1.0:2.6 | Gemma 4 26B-A4B Q4_K_S (April file), 192K, b13489, 2026-12-19 | against Vulkan on both cards: short replies 85.3 against 82.6 tok/s; reading 2,234 against 1,574 (98K) and 1,401 against 1,329 (188K); replies at depth 55.5 and 42.6 against 54.1 and 40.4; load 35.6 s against 48.7 s | adopted for the MoE model; the Pi file tasks scored 0/2 on CUDA twice against 2/2 on Vulkan, but the cause is the model: it wrote a sum into the file without working it out (45 for 88), and on Vulkan its first write was also wrong (72) before it checked and corrected it. Not a backend fault |
| CUDA + Vulkan mix, ubatch 1024, split 1.0:2.6 | Gemma 4 31B Q4_K_S (dense), 192K, b13489, 2026-12-19 | 26.3 tok/s short replies, reading 542 (98K) and 350 (188K), replies at depth 17.2 and 13.3; Pi 2/2, recall 3/3 | no Vulkan-only baseline run; dense models gained little elsewhere |
| CUDA + Vulkan mix with `--fit on` (target 1.5 GB), 131K | gpt-oss 120B MXFP4, b13489, 2026-12-19 | loads in 77 s with experts partly in RAM; about 25 tok/s generating (long-prompt reading not measured) | works, but slow: a planning reply took 213 s |
| CUDA + Vulkan mix, ubatch 1024, 196K | GLM-4.7-Flash Q8_0, b13489, 2026-12-19 | loads in 51 s; page prompts read at 1,060 to 1,940 tok/s and generated at about 71 tok/s | works; the model itself was weak in the job tests |
| CUDA + Vulkan mix with `--fit on`, DSpark drafter, 131K context | DeepSeek V4 Flash 0731 UD-IQ3_XXS (104 GB), b13489, 2026-12-20 | first try: the fit left the drafter no room on the B70 (Vulkan out-of-memory). Second try, 13 GB kept free for it: loaded in 27 min from a cold disk, GPUs 27 + 14 GB full, system RAM 18.8 GB free, fell to 7.8 GB on the first request and the watchdog stopped it. No speed measured | shelved: too large for 128 GB RAM plus 48 GB video memory at this context. Revisit with a 32K context or a more efficient approach |
| Fewer steps (20 instead of 30) | Qwen-Image 2512 Q8_0, sd-server, 1024x1024, 2026-12-20 | 61 to 66 s a picture against 90 to 123 s; quality not yet judged | speed gain, pending a blind check |
| Smaller quant (Q4_K_M, Q6_K) | Qwen-Image 2512, sd-server, 2026-12-20 | Q4_K_M 67 s, Q6_K 85 to 95 s against 90 to 123 s for Q8_0 | Q4_K_M faster; pending a blind check |
| Flash attention (`--attn-type off,diffusion=flash`) | Qwen-Image 2512 Q8_0, sd-server, 2026-12-20 | 88 to 92 s, no gain | rejected |
| Lightning 4-step and 8-step LoRAs | Qwen-Image 2512 Q8_0, sd-server, 2026-12-20 | 24 to 35 s and 30 to 38 s a picture; blind round: good hands and product, fake looking landscape and portrait | faster, mixed quality; needs the layer-prefix conversion |
| Qwen-Image 2.1 Turbo instead of 2512 | Q8_0, 8 steps, cfg 1, sd-server, 2026-12-20 | 7.8 s a picture (about 12x faster than 2512 Q8_0); good on 5 of 6 blind prompts | best fast pick for research-personal use |
| DFlash drafter (`--spec-type draft-dflash`) | Muse-Glimmer, both cards, 2026-12-19 | defaults: mean about +29% but one prompt was slower than no drafting; 8 draft tokens with p-min 0.7 gave no gain | model-specific; not adopted |
| Other engines (vLLM, EXL3, Strata, Gyro) | read, not run | their published numbers need Linux, other hardware or a llama.cpp fork | untested |
| N-gram drafting (`--spec-type ngram-mod`, defaults: match 24, 48 to 64 draft tokens) | Muse-Glimmer, Vulkan both cards, b13489, 32K context, temperature 0, 2 alternating cycles, 2026-12-21 | edit-a-file prompt 30.8 to 75.2 tok/s (+144%, 77% of drafts accepted); summary and fresh-writing prompts unchanged (30.7, 31.2); text identical to no drafting in all 24 comparisons | works on replies that repeat the prompt; no cost elsewhere; defaults are too long |
| N-gram drafting, short (`ngram-mod` with `--spec-ngram-mod-n-match 12 --spec-ngram-mod-n-min 8 --spec-ngram-mod-n-max 24`) | Muse-Glimmer, same setup | edit prompt 82.4 tok/s (+167%, 92% accepted); summary 30.5, writing 31.1 (a few useless 24-token drafts, within noise); text identical | **best n-gram setting**; needs no drafter file or video memory |
| N-gram drafting (`--spec-type ngram-map-k`, defaults) | Muse-Glimmer, same setup | edit prompt 83.1 tok/s (+169%, 91% accepted); summary 30.8, writing 30.9; text identical | equal to the short `ngram-mod` |
| N-gram drafting, short `ngram-mod` | NemoChonk Q4_K_XL, CUDA + Vulkan, b13489, 196,608 context, ubatch 1024, temperature 0, 2 cycles, 2026-12-21 | edit prompt 31.5 to 56.1 tok/s (+78%, 94% accepted); summary 32.1 against 32.2, writing 31.4 against 32.1; text identical | **adopt for NemoChonk** (its own MTP head was rejected at 25% accepted); not yet in config |
| DFlash drafter alone (`--spec-type draft-dflash -md dflash-...gguf`, 3 draft tokens by default) | Muse-Glimmer, Vulkan both cards, b13489, 32K context, effort low, 2026-12-21 | temperature 0 (2 cycles): edit 30.5 to 61.7 to 64.4 tok/s, summary 30.7 to 42.9 to 44.8, writing 31.2 to 54.8 to 57.3. Sampling as configured (temperature 1.0, top_p 0.95, top_k 64, 2 cycles): edit 58.7 to 60.9, summary 43.3 to 49.0, writing 53.3 to 55.4 | **gain of +42% to +94%, higher than the 2026-12-19 row** (one run each, 600 tokens, other prompts). Not byte-identical to no drafting (the thinking text differs after a few hundred characters); the answers read the same on the two prompts compared; not graded on the edit prompt |
| DFlash plus n-gram (`--spec-type draft-dflash,ngram-map-k`) | Muse-Glimmer, same setup | temperature 0: edit 100.6 to 101.7 tok/s (+230%), summary 43.2 to 44.2, writing 53.4 to 53.6. Real sampling: edit 91.9 to 92.0, summary 43.6 to 46.9, writing 53.2 to 54.8 | **best Glimmer setting so far**: the n-gram part adds on edits and costs nothing on other prompts. Needs the drafter file and its video memory. **At 196,608 context with effort high this changed: see the next two rows** |
| CPU threads `--threads` 6, 12, 16 (default 8) | NemoChonk Q4_K_XL, CUDA + Vulkan, b13489, 196,608 context, 2 cycles of 3 prompts, 2026-12-21 | decode averages: 8 threads 31.3 tok/s (range 29.5 to 33.2), 6 threads 31.5, 12 threads 30.1, 16 threads 30.3. The spread between cycles of the same setting (about 3 tok/s) is larger than the gap between settings | no gain; keep 8. The 12 and 16 runs were slightly slower. Replies are probably limited by memory speed for the experts that sit in RAM |
| `--fit-target 1024` instead of 1536 | NemoChonk, same setup | decode average 32.3 tok/s against 31.3 (+3%, inside the run-to-run spread); text differs from the 1536 run on two prompts because the layer split changes | not a clear gain; not adopted. Repeat after the RAM speed is fixed |
| RAM speed 2667 to 3333 MT/s (DDR4 memory clock raised in firmware settings) | NemoChonk Q4_K_XL, CUDA + Vulkan, b13489, 196,608 context, 2 cycles of 3 prompts, 2026-12-21 | decode average 31.3 to 35.3 tok/s (+12.6%) with the same settings; the 6-thread run 31.5 to 35.0; `--fit-target 1024` 32.3 to 36.3 | **adopted** (hardware setting, not in config). 25% more memory speed gave about half of that in replies, so the experts held in RAM are a large share of each token. The same applies to any model with CPU-held experts (DeepSeek) |
| `--fit-target 1024` instead of 1536 at the faster memory | NemoChonk, same setup | 36.3 against 35.3 tok/s (+3%), ahead of the default in both cycles, as in the 2667 MT/s run; text differs on two prompts because the layer split changes | small but repeatable gain; adopt for NemoChonk after a check at long context (less video memory left for the compute buffers) |
| KV cache q8_0 (`--cache-type-k q8_0 --cache-type-v q8_0`) with `--fit-target 1024`, same 196,608 context | NemoChonk Q4_K_XL, CUDA + Vulkan, b13489, 3333 MT/s memory, 2 cycles of 3 prompts, 2026-12-22 | decode average 36.4 to 39.2 tok/s (+8%); reading 473 to 563 tok/s (+19%) on the 12K summary prompt and 327 to 383 (+17%) on the 6K edit prompt. The smaller cache leaves room for more experts on the cards | **promising, not adopted**: quality at depth is unmeasured (run the three-codeword sweep and the tool script first; q8_0 KV was rejected for speed on two other models) |
| Context 131,072 instead of 196,608 (`--fit-target 1024`, f16 KV) | NemoChonk, same setup | decode 39.5 tok/s (+8.5%), reading 589 (+25%) and 394 (+20%) | same gain as quantizing, without the quality question, but gives up the 192K default; 128K is the stated minimum for agent models |
| Context 131,072 and q8_0 KV together | NemoChonk, same setup | decode 38.3 tok/s (+5%, below either alone; probably noise), reading 645 (+36%) and 444 (+36%) | best reading speed; choose between this and the two rows above after the quality check |
| Prompt cache in RAM (`--cache-ram`, default 8192 MiB) | Muse-Glimmer, Vulkan both cards, b13489, 65,536 context, 44,400-token prompt, 2026-12-21 | cold read 33 s; the same prompt after an unrelated one: 1.8 s with 44,400 of 44,405 tokens reused. The saved state of that prompt is only about 800 MiB (Glimmer keeps little per token) | already on by default; a 1200 MiB cache holds one such prompt, 512 MiB holds none (the log says "exceeds cache size limit, skipping") |
| Disk prompt cache (`--cache-disk PATH` with `--cache-ram 1200`, experimental) | Muse-Glimmer, same setup, three different 44,000-token prompts A, B, C, then a restart of the server | prompts pushed out of the RAM cache are written to the folder (2.4 GiB in 4 files for three prompts). A again: 14.2 s instead of 32.6 s (reloaded from disk, 44,217 of 44,222 tokens reused); **after a full restart of llama-server: 3.0 s** (44,217 reused). With an 8 GiB RAM cache nothing reached the disk, because nothing was pushed out | **works; worth adopting for long agent sessions** (a 44K prompt back in 3 s instead of 33 s; at about 330 tok/s a 190K prompt on NemoChonk is 10 minutes). Not yet checked: that a cache written by one model is ignored by another (use one folder per model until then), and the size of NemoChonk's states. Set `--cache-disk-max-size` to bound the folder |

| DFlash at full context (`--spec-type draft-dflash`) | Muse-Glimmer, Vulkan both cards, b13489, 196,608 context, effort high, sampling as configured, 2 cycles, 2026-12-22 | baseline 31.0 / 31.0 / 31.5 tok/s (edit / summary / writing). DFlash: edit 46.8 and 46.2, summary 40.9 and 42.1, writing 46.6 and 50.1; 48% to 57% of drafted tokens accepted. Reading speed fell about 20% to 30% (edit prompt 868 to 600 tok/s, summary 1,420 to 1,230) | **+32% to +59% decode; steady** across both cycles. Smaller than at 32K context with effort low (+42% to +94%) because the thinking text is harder to predict |
| DFlash plus n-gram, and n-gram alone, at full context with effort high | same setup | n-gram alone (`ngram-map-k`): edit 31.7 and 36.5, summary 31.0 and 30.6, writing 31.2 and 31.2 (baseline 31). DFlash plus n-gram: edit 44.4 and 59.6, summary 44.4 and 43.6, writing 44.7 and 43.8 | **n-gram alone is nearly useless here** (the +144% to +169% above came from short edits at effort low, where most of the output copies the input). DFlash plus n-gram is no better than DFlash alone except sometimes on edits, with large variation between cycles (44 vs 60). **Recommended Glimmer setting if one is adopted: DFlash alone**; adding n-gram is optional |

| q8_0 KV quality at depth (`--cache-type-k q8_0 --cache-type-v q8_0`) | NemoChonk, CUDA + Vulkan, b13489, 196,608 context, `--fit-target 1024`, effort low, 1 run, 2026-12-22 | three planted codewords at 90,000 tokens (two prompts) and 180,000 tokens: **f16 KV 9 of 9 found, q8_0 KV 9 of 9 found**. Decode 29.9 / 30.1 / 25.6 tok/s with q8_0 against 28.8 / 30.1 / 25.6 with f16. Reading: 90K 495 and 504 against 408 and 411; 180K 259 against 359 (one run each, unexplained) | **no recall loss found, speed gain at 90K and below**; one recall test cannot show subtle quality loss, so check real coding work before adopting q8_0 KV |
| n-gram drafting at depth (`ngram-mod`, short settings) | NemoChonk, same setup, 1 run | edit task after a 60,000-token prefix: 31.8 to 36.4 tok/s (+14%; 76% of drafts accepted), against +78% at short context. On the three codeword prompts decode was **slower** with n-gram: 17.6 / 26.6 / 18.3 against 28.8 / 30.1 / 25.6 | **not worth it for long agent sessions**: small gain on edits, a loss on prompts without repetition at depth. Use short context only, or skip |

| Glimmer Q8_0 (29.6 GB file, 8-bit) against UD-Q4_K_XL, plain and with DFlash | Muse-Glimmer, Vulkan both cards, b13489, 196,608 context, effort high, sampling as configured, 2 cycles, 2026-12-22 (the Local LLM Leaderboard, Hugging Face, scores Q8_0 at 73.5% on DeepSWE against 64.6% for UD-Q4_K_XL) | Q8_0 plain: 17.7 / 17.5 / 18.2 tok/s (edit / summary / writing), against 31 for Q4_K_XL (**-42%**). Q8_0 with the Q4_K_M DFlash drafter: edit 38.4 and 42.7, summary 29.5 and 34.4, writing 34.5 and 34.2 (48% to 70% accepted); that is +120% to +135% over Q8_0 plain, and about 10% to 40% above Q4_K_XL plain, but 10% to 25% below Q4_K_XL with DFlash. Reading speed about equal to Q4_K_XL (950 / 1,390 / 365 tok/s plain) | **Q8_0 with DFlash is the usable way to run Q8**: replies as fast as or faster than the current Q4_K_XL default, in return for 14 GB more memory. Whether the leaderboard's quality gain shows on our own work is not tested |

| Model recommendation order (`/v1/models/recommend`) | all tested models, 2026-12-23 | ranking by time per job put GLM-4.7-Flash first for `agent-coding` (it passes the single `tools` job fastest and is weak at most others) | **replaced by a curated quality order** (`prefer=quality`, the default; `scripts/eval/quality-notes.toml`); `time` and `speed` remain, and the reply flags a disagreement with `curated_first` |

## Ideas not yet tried

- Shifting `--tensor-split` toward the NVIDIA card where it has free memory.
- (Done 2026-12-19, see the table: Qwen4 gains, dense models do not.) The CUDA + Vulkan mix for the other models (Qwen4, Glimmer). NemoChonk reads four
  times faster with it; models that fit on the two cards may gain less, or lose to the
  transfer through system RAM. A reported 115 tok/s for Glimmer on one RTX 5070 Ti with
  llama.cpp is worth checking on the 4070 (with some experts in system RAM).
- An explicit layout for NemoChonk (`-ot` or `--n-cpu-moe`) instead of the automatic
  fit.
- Draft decoding with Qwen4's MTP head on the CUDA + Vulkan setup.
- A larger vision projector (Q8_0) on the GPU for Glimmer, to see whether the Vulkan
  garbage came from the 4-bit projector.

## Where llama.cpp itself could improve

These are hypotheses from our measurements, to confirm against the source before acting:

- **Intel buffer limit.** Prompt reading collapsed on the B70 when an attention tensor
  crossed the 4 GiB buffer size (Inkling, ubatch 512, near 87K tokens). Splitting that
  work into smaller buffers in the Vulkan backend might keep large micro-batches usable.
- **Vulkan work-group limit.** A micro-batch of 2048 stops the server on an assertion that
  the dispatch exceeds `maxComputeWorkGroupCount`. Splitting large dispatches would make
  big batches usable on the Arc card.
- **Vulkan vision projector.** The Glimmer projector gives wrong output on the Vulkan
  GPU path but works on the CPU, which points at a missing or wrong kernel for one
  operation.
- **Reading speed with drafting.** Draft decoding cost 17% of prompt reading. Skipping the
  draft model while a long prompt is being read would keep the reply gain without the
  reading loss.
- **Two-card cost for some models.** Inkling loses more than 3x on both cards. Finding
  which tensor or transfer causes it would show whether the split can be tuned per model.

## Adding a row

Record: the technique and its flags, the model file and checksum (from the registry), the
llama.cpp build, the date, the numbers before and after, and a verdict. One line is enough.
Negative results are as useful as wins.
