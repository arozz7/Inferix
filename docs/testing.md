# Testing a new model

Five tests compare models on one PC: a speed and recall sweep, five coding tasks, four
short prompts and a small game. They are in `scripts/eval/` and run on Windows. Past
scores are in [model-results.md](model-results.md); how the code is checked is at the
end of this section.

Run one GPU test at a time, with other GPU programs closed. Coding models here need at
least a 128K context, and 256K is better.

## Set up once

- `cargo build --release --features vulkan` (or your GPU feature).
- Python 3.12, then `pip install -r scripts/eval/requirements.txt`.
- [Pi](https://pi.dev) on `PATH`, with `rg` and `fd` in its `bin` folder (tested with
  0.74.2).
- Chrome, for the game check.
- For the coding tasks, a clone of
  [rasbt/local-coding-agent-evals](https://github.com/rasbt/local-coding-agent-evals),
  tested at commit `030184a`. It has no licence, so keep it outside this repository.
- Copy `scripts/eval/settings.example.toml` to `settings.local.toml` and set the paths.
  Results go outside the repository.

## For each new model

Add it to `config.toml` under `[[models]]` and stop any running server: each run starts
its own, on `127.0.0.1`, without the API key. Below, `run` stands for
`powershell -ExecutionPolicy Bypass -File scripts/eval/run.ps1`, and `NEW` for the
model's name in the config. `--config config.local.toml` tests another profile.

Every results folder gets `manifest.json` (llama.cpp build, model file, settings,
prompt hashes). Compare two scores only when the manifests differ in nothing but the
model.

### 1. Speed, recall, tool calls

```text
run sweep --results sweep-new NEW
```

Rows are in `results.jsonl`: reply speed, reading speed at half and near full context,
codewords found, the tool script and two Pi file tasks. A long reply that hits the
token limit without all codewords is marked `inconclusive`.

The long prompt is Rust source from the crate versions in `stages/corpus.txt`, read
from cargo's source cache. If the sweep says crates are missing (a new PC, or cargo
cleared sources it had not used), restore each exact version from an empty folder
outside the repository, then run the sweep again:

```powershell
cargo new restore-crate; Set-Location restore-crate
cargo add aho-corasick@=1.1.4    # the name and version the sweep reported
cargo fetch
```

Do not swap in other versions: the prompt would change.

### 2. Coding tasks

```text
run pack run --results pack-new NEW
```

Pi solves five tasks with file tools only. Then:

1. Read `contamination.txt`. Pi's file tools are **not** confined to the workspace. A
   `REACHED` line means the model read protected material: look at what it got before
   counting that task. Exit code 1 flags this, or search tools that did not work.
2. Read each `<model>/<problem>/artifacts/diff.patch`.
3. Test the ones you have read. This runs the model's code:

```text
run pack verify --results pack-new NEW/problem-01-tokenizer-regression
```

### 3. Four short prompts

```text
run prompts --results prompts-new NEW
run blind --results blind-new prompts-new
```

Replies are `<model>/<prompt>.reply.md`. Grade with
[the rubric](../scripts/eval/prompts/rubric.md):

- `debug` and `ambiguity`: score the shuffled copies in `blind-new/` first, then open
  `blind-new.key.json`. Copy several results folders into one blind folder to compare
  models without seeing names.
- The other checks run code. The rubric says which code block to take. Save it to a
  file in the results folder, **read it**, then:

```text
run grade debug <fix.py>
run grade edge <fetcher.py> --tests <test_fetcher.py>
run grade refactor <new.rs> --results grade-new
```

`grade edge` writes `grade.json` beside the module, so give each model its own folder.
Its network block is a guard against mistakes, not a sandbox. `grade refactor` builds
a copy of the repository with cargo, offline.

### 4. Game

```text
run shooter run --results shooter-new-1 NEW
run shooter run --results shooter-new-2 --seed 2 NEW
```

Read each `index.html`, then drive it in headless Chrome:

```text
run shooter check <results>/shooter-new-1/NEW/index.html
```

`check.json` and two screenshots appear beside the page. Score as the rubric says, and
play the games that run.

### 5. Record the scores

Add a row to [model-results.md](model-results.md): scores only, no logs or local paths.

## Checking the tests themselves

```powershell
powershell -ExecutionPolicy Bypass -File scripts/eval/test.ps1         # seconds, no GPU
powershell -ExecutionPolicy Bypass -File scripts/eval/test.ps1 -Slow   # minutes: graders, cargo, Chrome
```

Run them after changing anything under `scripts/eval/`. `verify.ps1` covers the Rust
code only. Changing a prompt, the crate list in `stages/corpus.txt` or the rubric makes
new scores incomparable with old ones, so note it in the rubric.

The short prompts fill in four patterns from
[How to evaluate a new AI model for real-world coding](https://gab.ai/blog/how-to-evaluate-new-ai-model-for-real-world-coding)
(gab.ai).

---

# Phase 2 — Smoke Test Checklist

Run these checks after building to verify Phase 2 works end-to-end.

## Prerequisites

- A GGUF model file present at the path set in `config.toml` → `model.model_path`
- For GPU tests: CUDA Toolkit 12.x, CMake, and LLVM on PATH

---

## 1. CPU-only build (no GPU, no libclang required)

```sh
cargo build --no-default-features
```

**Expected:** Compiles without errors. No GPU drivers or LLVM needed.

---

## 2. CUDA build

```sh
# Windows — CMake must be on PATH
$env:PATH = "C:\Program Files\CMake\bin;" + $env:PATH
cargo build --features cuda
```

**Expected:** Compiles. llama.cpp C++ is compiled via CMake (slow on first build).

---

## 3. `list` command (no model file needed)

```sh
cargo run --no-default-features -- list
```

**Expected:** Prints models found in `config.toml` → `model.models_dir`, or
"No models found in: models".

---

## 4. `run` command — no backend (should fail with helpful error)

```sh
cargo run --no-default-features -- run
```

**Expected:** Error message explaining which feature flags to use, not a panic.

---

## 5. `run` command — CUDA (requires model file)

```sh
# Windows
$env:PATH = "C:\Program Files\CMake\bin;" + $env:PATH
cargo run --release --features cuda -- run
```

**Expected:**
1. "Loading model: ..." printed
2. Model weights load (may take 10–30 s for 14.7 GB)
3. "Model ready: <name> (<N> ctx)" printed
4. `> ` prompt appears
5. Type a message, press Enter → tokens stream in real time
6. After generation: `[INFO] generation complete tokens=N tps=X.X ctx=N`
7. New `> ` prompt appears
8. `/quit` exits cleanly

---

## 6. Multi-GPU verification (RTX 4070 Ti Super + RTX 2060)

During `run`, open a second terminal and run:

```sh
nvidia-smi
```

**Expected:** Both GPU 0 (4070 Ti Super) and GPU 1 (2060) show non-zero memory usage,
confirming that model layers are split across both GPUs.

---

## 7. Context size limit

- Set `context_size = 512` in `config.toml`
- Run `cargo run --features cuda -- run`
- Send a very long message (>512 tokens)

**Expected:** Generation may truncate or the model may produce degraded output,
but the binary should not crash or panic.

## 8. Note renderer: drums and no recording (phase 42)

Python (needs the notes environment's `tinysoundfont`, `numpy` and `soundfile`, and a SoundFont
with a drum kit such as GeneralUser GS; skipped without them):

```text
INFERIX_TEST_SOUNDFONT=path/to/GeneralUser-GS.sf2 python -m unittest discover -s scripts/media/tests
```

By hand, with `[media.music.notes]` set up, a four-second drum loop with no recording:

```text
curl -o beat.wav http://127.0.0.1:7432/v1/audio/notes -F length=4 -F instrument=drums-power \
  -F 'notes=[{"start":0,"end":0.2,"pitch":36},{"start":0.5,"end":0.7,"pitch":38}]'
```

**Expected:** `beat.wav` is 4.0 seconds of 48 kHz stereo audio with a bass drum at 0 s and a
snare at 0.5 s. A request with neither `audio` nor `length` gets 400 naming both; `drums` with a
`pitch` of 26 or 88 gets 400 naming the 27 to 87 range.

---

## Known Limitations (Phase 2)

- `serve` and `bench` commands are stubs (they `bail!` with a Phase 4/3 message)
- `tokenize()` / `detokenize()` on the backend are approximations only
- KV cache type is hardcoded to Q4_0 (Phase 3 will read it from config)
- No conversation context pruning — very long conversations will eventually fill the KV cache
