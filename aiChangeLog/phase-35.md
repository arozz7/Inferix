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

### Run with a model

LFM3 1.7B completed the sweep and the coding tasks with these scripts on 2026-12-01.
The figures are recorded with part B.

### Risks

- Windows only (process control, memory and GPU counters).
- The long prompt depends on exact crate versions in cargo's source cache, which can go
  missing. The sweep then stops and names them; restore steps come with part B.
- Pi's file tools are not confined to the workspace. The check reports outside reading
  and does not prevent it.
