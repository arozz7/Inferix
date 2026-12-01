# Phase 33: Granite 4.2 8B and LFM3 1.7B

30 November 2026. Two models were tried beside those already tested. Documentation
only; no code changed.

## Files

| File | Change |
|------|--------|
| `README.md` | Results for both models under "Tested Models", and a `[[models]]` example. |
| `aiChangeLog/phase-32.md` | Records the later test from a second device. |

## Method

- llama.cpp b12774 (Vulkan), one run per setup.
- The long run sends a prompt about 6,000 tokens short of the context size, with
  a codeword planted near its start, and asks for it. Replies are limited to
  2,000 tokens. Follow-up, unrelated and return requests come after it.
- Tool checks: `scripts/deploy/smoke-tools.ps1` through Inferix, then two file
  tasks in Pi with only its read, write and edit tools.
- Sampling values are from each model card.

## Results

Speeds are tokens per second; "short" is the reply to the short, unrelated
request.

| Setup | Cards | Read | Reply at depth | Short | GPU memory | Codeword |
|-------|-------|------|----------------|-------|------------|----------|
| Granite Q6_K, 128K | B70 | 125K in 266 s | 13.5 | 53 | 26.7 GiB | second turn |
| Granite Q6_K, 128K | both | 125K in 168 s | 15.0 | 56 | 28.2 GiB | second turn |
| Granite BF16, 128K | both | 125K in 249 s | 6.2 | 30 | 36.4 GiB | first reply |
| Granite Q6_K q8_0, 256K | B70 | 256K in 117 min | 1.9 | not run | 29.0 GiB | not verified |
| LFM3 BF16, 256K | B70 | 256K in 218 s | 45 | 109 | 6.6 GiB | missed |

- LFM3 codeword by prompt size: found at 16K and 32K, missed at 125K and 256K,
  inconclusive at 64K (reply cut off). At 125K it read in 69 s and replied at 65
  tokens per second.
- With `--no-reasoning-preserve`, follow-ups after a 32K prompt reused the prompt
  cache for both models.
- Granite Q6_K on the B70 and LFM3 passed the tool script (4/4 each) and both Pi
  tasks. The BF16 file was checked with llama-server directly, not through
  Inferix.

## Assumptions and risks

- One run each, with one codeword at one position; recall may differ between runs.
- Coding quality was not measured.
- The 256K Granite run raised the context limit with `--override-kv` and no
  position scaling. It reached its time limit before the second turn. Why it was
  so slow is not established; the q8_0 cache is suspected.
- Why BF16 on both cards replied so much slower than Q6_K at depth, by more than
  its larger weights alone would suggest, is not established.
