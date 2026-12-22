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
- RAM speed 2667 to 3333 MT/s (memory clock raised in firmware settings): NemoChonk replies +12.6%.
- NemoChonk with q8_0 KV or a 131,072 context: +5% to +8.5% replies, +17% to +36% reading.
- Disk prompt cache (`--cache-disk`): a 44,000-token prompt returns in 3 s after a full server
  restart instead of 33 s.
- No effect: CPU thread counts 6, 12, 16; `--fit-target 1024` is a small gain (+3%).

## Not changed
No `config.toml` or code change was made. Adopting any of this (profiles with n-gram or DFlash,
`--cache-disk`, the KV choice) needs the owner's approval and, for q8_0 KV, a quality check.

## Still to test
- Whether a disk cache written by one model is ignored by another.
- DeepSeek V4 Flash (shelved: needs more RAM than 128 GB plus 48 GB video memory at 131K).
- Outside llama.cpp: ik_llama.cpp, KTransformers, the OpenVINO backend, a cascade of models.
- Higgs Audio v3 TTS (see `docs/models-to-watch.md`).
