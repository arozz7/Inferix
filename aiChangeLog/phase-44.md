# Phase 44: speed ideas beyond the defaults (2026-12-21 to 2026-12-22)

Started from a read of a published llama.cpp fork that claims fast CPU inference. No code from it
was run or copied (custom licence, one company's benchmarks on one machine). Its ideas were tried
on stock llama.cpp b13489 instead. Every result is a row in
[`docs/optimization-history.md`](../docs/optimization-history.md).

## Method
- One `llama-server` per variant (not Inferix), run in alternating cycles (A, B, C, A, B, C), three
  prompts each: an edit that repeats the input, a summary, fresh writing.
- Decode speed and draft acceptance come from the server's own timings.
- Lossless claims are checked by comparing the output text with the baseline's (temperature 0).
- A gain is reported only if it is larger than the spread between cycles of the same setting.
- The test harness is a scratch script and is not in the repository yet.

## Results
- N-gram drafting (`ngram-mod`, short settings, or `ngram-map-k`): +169% on Glimmer and +78% on
  NemoChonk for replies that repeat the prompt, no cost elsewhere, text identical.
- DFlash drafter on Glimmer: +42% to +94% at the configured sampling; with n-gram on top, edits
  reach +200%. Not byte-identical to no drafting.
- Glimmer at 196,608 context, effort `high`, configured sampling: baseline 31 tok/s; DFlash +32% to +59%; n-gram alone about +0% to +17% (only one edit run gained); DFlash plus n-gram no better than DFlash alone.
- NemoChonk at depth (1 run): q8_0 KV found 9 of 9 codewords at 90K and 180K, same as f16, and read faster at 90K. n-gram at depth: +14% on an edit after 60K tokens but slower on other long prompts, so not recommended for long sessions.
- Glimmer Q8_0: 17.7 tok/s plain (-42% against Q4_K_XL); with DFlash 29 to 43 tok/s, equal to or above the Q4_K_XL default. The leaderboard scores Q8_0 higher (73.5% against 64.6%).
- RAM speed 2667 to 3333 MT/s (memory clock raised in firmware settings): NemoChonk replies +12.6%.
- NemoChonk with q8_0 KV or a 131,072 context: +5% to +8.5% replies, +17% to +36% reading.
- Disk prompt cache (`--cache-disk`): a 44,000-token prompt returns in 3 s after a full server
  restart instead of 33 s.
- No effect: CPU thread counts 6, 12, 16; `--fit-target 1024` is a small gain (+3%).

## Applied to the live config (2026-12-22, owner approved; `config.toml` is not in the repo)
- New entry `Muse-Glimmer-1.5-30B-dflash`: b13489 Vulkan build, `spec_type = draft-dflash` and the drafter file. Checked through Inferix: 40 and 36 tok/s on short replies (baseline 31), drafts accepted. The startup Glimmer entry is unchanged (b12995, no drafting) as the fallback.
- `NemoChonk-Nano-95B`: `--fit-target 1024`, 4096 MiB RAM prompt cache and a 20 GiB disk prompt cache folder. Checked through Inferix: 35 and 36 tok/s. The disk folder stays empty until a prompt is evicted from the RAM cache.
- Not applied: q8_0 KV and the 131,072 context for NemoChonk (a recall test is not a quality test, and 131K goes against the 192K default), n-gram (no benefit at depth) and thread counts (no effect).

## Still to test
- Whether a disk cache written by one model is ignored by another.
- DeepSeek V4 Flash (shelved: needs more RAM than 128 GB plus 48 GB video memory at 131K).
- Outside llama.cpp: ik_llama.cpp, KTransformers, the OpenVINO backend, a cascade of models.
- Higgs Audio v3 TTS (see `docs/models-to-watch.md`).
