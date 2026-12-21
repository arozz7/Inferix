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
