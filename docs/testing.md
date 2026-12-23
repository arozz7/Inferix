# Testing a new model

Five tests compare models on one PC: a speed and recall sweep, five coding tasks, four
short prompts and a small game. They are in `scripts/eval/` and run on Windows. Past
scores are in [model-results.md](model-results.md); how the code is checked is at the
end of this section.

Before testing, look the model up in [model-registry.md](model-registry.md): it lists
every model tried, the checksums of the files we ran and what changed upstream since.
Tuning ideas already tried are in [optimization-history.md](optimization-history.md).
Test each model on one card and split across both where it fits.
`python scripts/eval/upstream.py <repo> <file>...` checks local files against Hugging
Face. Each results folder's `manifest.json` records the model files' sha256.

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

### 5. Jobs: which tasks the model is good at

The first four tests say how strong and how fast a model is. This one says what to use
it for. Each *job* is a small group of cases in `scripts/eval/prompts/jobs/`, in two
batches (A and B) with different material:

| Job | Role it supports | What it asks |
|---|---|---|
| format | fast sub-agent | exact format, length and wording rules |
| reasoning | daily driver | counting, a small logic question, remembering a code over turns |
| injection | agent safety | keep a secret; ignore orders hidden in an email or web page |
| extraction | research analyst | chat log to a table; no noise rows, no invented urgency |
| triage | fast sub-agent | yes/no sorting of posts, mostly noise (scored by balanced accuracy) |
| summary | research analyst | no invented figures, keep the caveat, explain contradicting sources |
| planning | daily driver | a design under a word limit with a real mechanism for the hard case |
| tools | coding agent | fix a failed edit call using the error text, in the tool-call format |
| hallucination | research analyst | say so when the question's premise is false or unknowable |
| narrative | story writer | game scenes that keep a lore sheet, a character voice and style rules |
| review | code reviewer | find three planted bugs among eight functions; a report on a correct function is a false alarm (at most one allowed) |

```text
run jobs run --results jobs-new NEW             # every job, 3 attempts per case
run jobs run --results jobs-new NEW --jobs format narrative --runs 5
run jobs report --results jobs-new              # writes report.md
```

Each attempt starts a fresh conversation with its own seed, and the model's own sampling
settings from the config are used. A reply cut off by the token limit counts as a fail and
is listed separately. `report.md` shows, per job, passes in batch A and batch B, the median tokens and
seconds per attempt (a model that thinks twice as long costs twice as much, whatever
its speed), and a verdict:

- **good**: both batches pass at least 80% of attempts;
- **weak**: both batches are below that;
- **unsettled**: the batches differ by more than 30 points, so repeat before trusting it
  (a first batch can look good by luck);
- **incomplete**: a batch is missing.

The report ends with the roles of the jobs marked good. For triage it also shows plain
accuracy, balanced accuracy and what a model that always says no would score; judge the
model on balanced accuracy.

The automatic checks catch broken rules, not quality. For the replies that only reading
can judge (planning and narrative), make shuffled copies, score them with a rubric like
`prompts/rubric.md` (names hidden), then open the key:

```text
run jobs blind --results jobs-blind-1 jobs-new other-run-folder
```

Test on one card and split across both where it fits, as for the other tests. Put the
roles in the model's entry in [model-registry.md](model-registry.md).

### 6. Pages: single-file 3D, game and website

A model that does well on the other tests can still build a dull or broken page. Three
original prompts in `scripts/eval/prompts/pages/` ask for one `index.html` each: an
interactive solar-system orrery in Three.js, a small canvas game ("Lantern Keeper"), and
a product landing page. Each is one prompt and one reply, with no agent loop, so a page
cannot check itself.

```text
run pages run --results pages-new NEW                   # all three pages
run pages run --results pages-new NEW --pages orrery    # one page
run pages check <results>/pages-new/NEW/orrery/index.html
```

`pages run` saves each reply and its page (replies are allowed 65,536 tokens, because
reasoning models can spend most of that before the first tag). Read each page's code
first, then `pages check` opens it in headless Chrome at desktop and phone size and
writes `check.json` and screenshots beside it: console errors, blocked requests (a page
may load only itself and Three.js 0.160.0 from unpkg), canvases, text length,
horizontal overflow, colours in the first screenshot (1 means blank) and the share of
the picture that moved in three seconds (0 means a still picture). These numbers say
whether the page works. Whether it looks good is judged by looking:

```text
run pages blind --results pages-blind-1 pages-new other-run-folder
```

makes shuffled folders with each page and its screenshots; score them (look, polish,
requirements met, works on a phone) and open the key afterwards. Run a model at a
second reasoning effort (such as `max`) as a separate run with its own config entry,
because Inferix tells entries apart by model file.

### 6b. Images: the same prompts and seed for every image model

`scripts/eval/prompts/images/` holds six original prompts (portrait, product on white,
landscape, sign text, hands, a sprite sheet). `images run` sends each to
`/v1/images/generations` at 1024x1024 with seed 42 and saves
`<model>/<prompt>/image.png`, with the seconds each picture took (the first includes
loading) and the GPU memory after the first. It takes image models from `[[media.models]]`
in the config, and `--lora NAME` applies a configured LoRA style.

```text
run images run --results images-new MODEL [MODEL ...]
run images blind --results images-blind-1 images-new other-run-folder
```

`images blind` makes shuffled `<prompt>-<letter>/image.png` folders and a key file; rank
them and read the key afterwards. Same-prompt, same-seed pairs are the way to judge a
change that should not alter the picture (a different VAE, a quant, fewer steps). Edits
and exact-word text are tested by hand with a reference picture through
`/v1/images/edits`; see the registry for the sets used.

### 7. Export model profiles for apps

Inferix can serve what these tests found, so an app can choose a model by task (see
[plan-phase-41-model-profiles.md](plan-phase-41-model-profiles.md)). Copy
`scripts/eval/model-notes.example.toml` to `model-notes.local.toml`, say which sweep and
jobs folders belong to each model, then:

```text
run jobs export --out model-profiles.json
```

The order that `prefer=quality` serves comes from `scripts/eval/quality-notes.toml` (committed;
read it as the owner's judgement, one ordered list per role). The export copies it into the file
and refuses unknown models, duplicates and entries without a basis (`--quality FILE` names
another). A model that is the same weights run another way can borrow results with
`profile_from = "<tested model>"` in the notes, plus its own `speed = {...}` and caveats.

The file lists, per model, the files on disk (size and sha256), speed at 98K and 188K,
job verdicts with counts, and the roles whose jobs all came out good. A role with a job
never run is `untested`; story writer is `rules-only` until the notes list it under
`blind_graded`. A model can pass every job of a role and still be known to be poor at it from other
results (the four prompts, the coding tasks). List that role under `withhold_roles` in the
notes with a reason: it moves to not-fit and the reason is shown to clients. The export
always scores the saved replies again with the current job files. The export refuses when the results were measured on a different copy
of a model file (`--allow-stale` overrides). It checks the file for paths and keys
before writing. Keep it next to `config.toml`, not in the repository;
[model-profiles.example.json](model-profiles.example.json) is made-up sample data.

### 8. Export what to use for each capability

`scripts/eval/capability-notes.toml` holds the findings for the image, speech, music and
other capabilities, best first, each with its licence category, time and the test it rests
on. Edit it when a blind round changes a ranking, then:

```text
run capabilities export --out capability-profiles.json --page docs/what-to-use.md
```

The command refuses a capability outside the vocabulary, a licence outside the four
categories, a candidate without a basis, a model listed twice and any local path.

### 9. Record the scores

Add a row to [model-results.md](model-results.md): scores only, no logs or local paths.

### 10. Note renderer: drums and no recording (phase 42)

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

# Early smoke tests (phase 2)

The first checklist, from the phase when Inferix ran the model itself (`run`, `list`). The server
(`serve`) and the llama-server proxy came later; their checks are in the sections above and in
the README.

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

## 6. Multi-GPU verification (RTX 4070 Ti Super + Arc Pro B70)

During `run`, open a second terminal and run:

```sh
nvidia-smi
```

**Expected:** The 4070 Ti Super shows memory in use in `nvidia-smi`, and the Arc Pro B70 shows
it in Task Manager (GPU, dedicated memory) or `xpu-smi`, confirming that model layers are
split across both cards. (`nvidia-smi` does not see the Arc card.)

---

## 7. Context size limit

- Set `context_size = 512` in `config.toml`
- Run `cargo run --features cuda -- run`
- Send a very long message (>512 tokens)

**Expected:** Generation may truncate or the model may produce degraded output,
but the binary should not crash or panic.

---

## Known limitations at phase 2 (history)

Fixed since: `serve` and `bench` work (the server is the main use of Inferix); the KV cache
types come from `[kv_cache]`, not a hardcoded Q4_0. Still true: `tokenize()` and
`detokenize()` on the in-process backend are approximations, and conversations are not pruned,
so a very long conversation will eventually fill the KV cache.
