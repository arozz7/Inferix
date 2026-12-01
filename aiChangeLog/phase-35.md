# Phase 35: model tests in the repository

Plan: [`docs/plan-phase-35-model-eval.md`](../docs/plan-phase-35-model-eval.md), approved
2026-12-01. The scripts were copied from an unversioned folder on one PC and then
changed here; nothing there was deleted.

## Part A: sweep, coding pack and contamination check (tasks 35.1-35.6)

### Files

| Old script | New file |
|------------|----------|
| paths written into each script | `scripts/eval/common/settings.py`, `settings.example.toml` |
| `sweep.py`: config copy, server, watchdog, chat, memory | `common/inferix.py` |
| `sweep.py`: result rows | `common/results.py` |
| Pi set-up repeated in `verify_pi.py` and `pack_run.py` | `common/pi.py` |
| new | `common/manifest.py` |
| `sweep.py`: per-model checks | `stages/sweep.py` |
| `sweep.py`: `long_prompt` | `stages/corpus.py`, `stages/corpus.txt` |
| `verify_pi.py`: the two file tasks | `stages/pi_tasks.py` |
| `pack_run.py`, `pack_selftest.py` | `stages/pack.py`, `tests/test_pack.py` |
| `search_check.py`, `search_check_test.py` | `stages/contamination.py`, `tests/test_contamination.py` |
| each script's own `__main__` | `evaluate.py`, `run.ps1` |
| new | `test.ps1`, `requirements.txt` |

`verify_tools.py`, `verify_inferix.py` and `context_test.py` are no longer needed: the
sweep imported them only through `verify_pi.py`.

Also changed: `.gitignore` (local settings, `eval-results/`, `__pycache__/`).

### Behaviour changes

- Results go to the `results` setting, which must be outside the repository.
- Model names must be given. The old sweep had a built-in list of five.
- Each results folder gets `manifest.json` before the server starts: repository commit,
  Pi and llama-server versions, model file names and sizes, config settings and a hash
  of each prompt. The server section and secrets are left out, and paths are cut to
  file names.
- The contamination check runs after `pack run`, protects the results folder, the listed
  folders, the pack clone, `scripts/eval/` and the repository's config files, and stops
  if one is missing. A finding gives exit code 1.
- `pack verify` takes only named workspaces and refuses a name outside the results folder.
- The long prompt reads a fixed list of 37 crates from this repository's `Cargo.lock`,
  not the whole cargo cache. **The text differs from the 2026-11-30 runs**, so read
  speed and recall from the long prompt start a new baseline.
- The repository location comes from the script's own position, not from a setting
  (the plan listed it as a setting).
- The config copy also removes an indented `api_key` line and refuses to continue if any
  key remains.

### Checked without a GPU

- Short prompts, token limits, codeword words, question, follow-up, Pi tasks, pack
  prompts, protected file names, Pi tools and the task time limit equal the old scripts.
- On the saved coding runs the contamination check gives the earlier results: two calls
  reaching protected folders and four failed attempts in the second run, missing search
  tools in the first, nothing in the check run.
- Manifests made from both local configs hold neither the API key nor the home folder
  name.

## Part B: prompts, graders, game and documents (tasks 35.7-35.10)

### Files

| Old file | New file |
|----------|----------|
| `prompt_run.py` | `stages/prompts.py` |
| `shooter_run.py` | `stages/shooter.py` |
| `blind_copies.py` | `graders/blind.py` |
| `grade_debug.py` | `graders/debug.py` |
| `grade_edge.py` | `graders/edge_cases.py` (runner), `graders/edge_checks.py` (checks, server) |
| `grade_refactor.py`, `refactor_diff_main.rs` | `graders/refactor.py`, `graders/refactor_diff_main.rs` |
| `shooter_check.py` | `graders/shooter_check.py` |
| `prompts/*.txt`, `shooter_prompt.txt` | `prompts/` (byte-identical) |
| `prompt-rubrics.md` | `prompts/rubric.md` |
| `grader-selftest/` | `tests/fixtures/`, `tests/test_graders.py` |
| `model-summary.md`, `prompt-scores.md` | `docs/model-results.md` (scores only) |

Also changed: `docs/testing.md` (how to test a new model), `README.md` (pointers, and
the sentence saying coding quality had not been compared), `requirements.txt`
(Playwright).

### Behaviour changes

- Prompt rows record `cut_off`.
- `blind` takes results names, refuses a source without replies and never replaces an
  earlier blind folder.
- The debug grader's second test path is `models/a/b-Q6_K_M.gguf`, not a local path.
- The edge-case grader scores 0, instead of stopping, for a module with a syntax error.
- The refactor grader takes the old code from commit `6828064` (the same parser as the
  commit used before) and builds under `<results>/refactor-work/`.
- The game check runs Chrome with its sandbox on (Playwright turns it off by default)
  and also blocks and lists web sockets.
- The rubric names the new commands and writes down the game rule; no rule changed.

## Acceptance (2026-12-01)

### Without a GPU

| Check | Result |
|-------|--------|
| Repository graders on the saved, already reviewed replies | Same results: 5 edge-case modules (score, each check, own tests), 5 rewrites (compile, tests, lint, differences, function lengths), 5 debug fixes (points, pass pattern) |
| Contamination check on the saved coding run | Same two calls reaching protected folders |
| Prompt files | Byte-identical to the ones used before |

### One run of LFM3 1.7B (256K) through every stage

| Stage | Now | Before |
|-------|-----|--------|
| Reply speed (median) | 120.4 tok/s | 118.9 tok/s |
| Reading near full context | 1182 tok/s at 254K | 1183 tok/s at 254K |
| Codewords near full context | 3/3, follow-up wrong | 1/3 (different prompt text) |
| Tool script and Pi file tasks | passed | passed |
| Coding tasks | 4/5, the same task failed, about 3 minutes (4 of 5 diffs differ; Pi runs have no fixed seed) | 4/5, 264 s |
| Contamination check (ran by itself) | clean, 27 searches worked | |
| Four prompt replies | byte-identical to before | |
| Graders on the code from those replies | debug 0 run points, edge 7.3, rewrite does not compile | the same |
| Game page | identical page and error | |

The codeword result shows how much the long-prompt text matters: compare recall only
between runs of the new corpus. No result file holds the API key, and no server was left
running.

## Risks

- Windows only (process control, memory and GPU counters).
- The long prompt depends on exact crate versions in cargo's source cache. `Cargo.lock`
  is not tracked, and cargo removes sources it has not used for a while, so they can go
  missing. The sweep then stops and names them; `docs/testing.md` says how to restore
  them.
- The sweep, coding-task and game runners were exercised with one model. Other models
  have not been run with the new scripts.
- Pi's file tools are not confined to the workspace. The check reports outside reading
  and does not prevent it.
