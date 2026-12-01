# Plan: put the model tests in the repository (phase 35)

Status: **approved 2026-12-01**, all five decisions as recommended. Progress is in
[`aiChangeLog/phase-35.md`](../aiChangeLog/phase-35.md).

## Why

Five tests compared five local models (2026-11-30 to 2026-12-01): a speed and recall
sweep, a five-task coding pack through the Pi agent, a game prompt and four short
prompts. They are meant to be reused for future models, but they are about 2,800 lines
of unversioned scripts in one folder on one PC.

| # | Problem today |
|---|---------------|
| 1 | No version history, so a changed prompt or grader cannot be detected. |
| 2 | Drive paths are written into the scripts. |
| 3 | `sweep` imports a chain of four older drivers, each with its own entry point and paths. |
| 4 | The long-prompt text comes from whatever Rust crates are cached, so it can change between runs. |
| 5 | A run does not record which llama.cpp build, model file, settings or prompt text produced it. |
| 6 | Pi's file tools are not confined to the workspace, so a model can read answers and local files. |

## Decisions needed

| ID | Question | Recommendation | Cost of the other choice |
|----|----------|----------------|--------------------------|
| 1 | Where does the code live? | `scripts/eval/`. | A top-level `eval/` is easier to find, but adds a folder outside the project's layout. |
| 2 | Language | Keep Python, with thin `.ps1` entry points. | A Rust rewrite replaces tested code, needs every grader proven again, and still needs Python to run Python answers. |
| 3 | `scripts/dev/verify.ps1` | Leave it Rust-only. Add `scripts/eval/test.ps1` for the eval self-tests, run when that folder changes. | Adding them to `verify.ps1` makes every push need Python, pytest and Playwright. |
| 4 | Score tables | Publish a summary table in `docs/`, without logs or local paths. | Kept local, the comparison exists on one PC only. |
| 5 | Prompts, rubric and graders in this **public** repository? | Publish them. | Public text may reach future models' training data, and the graders show the expected answers. Keeping them private avoids that, but they are then unversioned here and nobody else can rerun the tests. |

The four short prompts fill in patterns from a gab.ai article on evaluating coding
models; the README will credit it.

## Scope

| Moves into `scripts/eval/` | Stays outside |
|----------------------------|---------------|
| Sweep, coding-pack runner, contamination check | `shooter_play`, `shooter_followup`, `shooter_aim` (patch three particular games) |
| Game prompt runner and page check | Speed and drafting probes |
| Four-prompt runner, three graders, the Rust comparison program, shuffled-copy script | Older server test drivers |
| The prompts and the grading rules | All results, logs, model replies and Pi sessions |
| | The `rasbt/local-coding-agent-evals` pack |

The rasbt pack has no licence, so nothing from it is copied in. Its location is a
setting, and the plan records the commit tested against (`030184a`).

Nothing in the old folder is deleted. Files are copied, then changed in the repository.

## Layout

```
scripts/eval/
  run.ps1                  stage, results name, model names
  test.ps1                 quick self-tests; -Slow adds the ones that build with cargo
  settings.example.toml    copy to settings.local.toml (gitignored)
  common/                  settings, server, Pi runner, results, run manifest
  stages/                  sweep, pack, contamination, shooter, prompts
  graders/                 debug, edge cases, refactor, shooter page check, shuffled copies
  prompts/                 prompt texts and rubric
  tests/
```

Architecture check: stages hold the logic and receive the server, Pi runner and results
writer as arguments. `common/` holds the side effects. Tests pass fakes for all three,
so no GPU, model or network is needed.

## Rules the move must keep

- **Results stay outside the repository.** Today every runner writes beside its script.
  The results location becomes a required setting, a location inside the repository is
  refused, and `.gitignore` lists `eval-results/` as a backstop.
- **The contamination check gets explicit locations.** It now finds protected folders
  from its own position; after a move that would silently flag nothing. The locations
  become required, and a missing one stops the run. Protected: the results folder,
  earlier bench folders, the pack, `scripts/eval/` and the repository's config files
  (they hold the API key).
- **Local paths live in `settings.local.toml`**, in the same pattern as
  `config.example.toml`: repository, results, bench folders, pack, Pi's `rg`/`fd`
  folder and the corpus source.
- **No secrets in copies.** The test config copy listens on 127.0.0.1 and has no API key.
- **Model code is read before it runs.** Graders take a file a person has chosen; no
  step extracts a reply and runs it in one go. The graders' network block is not a sandbox.

## Phase 35 tasks

Unit tests are written before each task's code. Existing tests move first and must fail
against an empty module.

| Task | Change | Tests first |
|------|--------|-------------|
| 35.1 | Settings file and checks. | `missing_setting_is_named`, `results_inside_repository_is_refused`, `missing_protected_folder_is_refused` |
| 35.2 | Extract the helpers the sweep uses into `common/` (config copy, start and stop only its own server, watchdog, chat, Pi runner), ending the import chain. | `config_copy_has_no_api_key_and_listens_locally`, `refuses_when_a_server_is_running`, `agent_folder_gets_search_tools` |
| 35.3 | Run manifest in each results folder: llama.cpp build, model file name and size, config profile, seed, Pi version, hash of each prompt. | `manifest_holds_no_secret`, `changed_prompt_changes_its_hash` |
| 35.4 | Contamination check with explicit locations, run automatically after a coding-pack run. | The 13 tests in `search_check_test.py`, plus `eval_folder_is_protected`, `repository_config_is_protected` |
| 35.5 | Sweep, with the long-prompt corpus pinned to a list of crate names and versions. | `missing_corpus_crate_is_named`, `same_seed_gives_same_prompt` |
| 35.6 | Coding pack: run and verify. | The cases in `pack_selftest.py`: a real fix passes, a run that touches tests fails |
| 35.7 | Four-prompt runner and shuffled copies. | `cut_off_reply_is_recorded`, `shuffled_names_do_not_show_the_model` |
| 35.8 | Graders. The refactor grader archives commit `6828064` (on `main`; same parser as the commit used so far), so it keeps working if the old parser is deleted later. | From `grader-selftest/`: good edge-case answer 11/11, flawed one 7/11 on the same checks; good debug fix 3 of 3 fix points, the prompt's own code 1; unchanged function 0 differences, altered one more than 0 (slow) |
| 35.9 | Game prompt runner and page check. Playwright and Chrome are needed for this stage only. | `html_is_taken_from_the_reply`, a working page passes the check and one with a syntax error is reported |
| 35.10 | `docs/testing.md` how-to for a new model, `aiChangeLog/phase-35.md`, `.gitignore`, pinned Python requirements, README pointer, score table if decision 4 is yes. | `test.ps1` and `verify.ps1` pass |

Delivery: branch `feature/phase-35-model-eval` from `main`, two pull requests (35.1-35.6,
then 35.7-35.10).

## Acceptance: the move changed nothing

None of this needs a GPU.

1. The repository graders, run on the saved replies, give the same results as
   `grade-edge-1/`, `grade-debug-1/` and `grade-refactor-1/`.
2. The contamination check on the saved coding run (`pack-2`) reports the same two
   calls reaching protected folders.
3. Prompt hashes match the copies used for the 2026-11-30 and 2026-12-01 runs.

Then one real run of the smallest model through all stages, with the GPUs free.

## Before starting

- Pull requests #6 and #7 merged. #7 is needed to run LFM3 through the sweep.
- Phase numbers 33 and 34 belong to those two requests.

## Costs and risks

- Type hints are added as files move, which the Python standard requires. This is extra
  work on every file and a chance to introduce faults, covered by the acceptance checks.
- Pinning the corpus changes the long prompt once. Read speeds remain comparable; earlier
  recall results used different text.
- The tests stay Windows-only (process control, memory and GPU counters).
- One attempt per model remains a small sample.

## Not in this phase

- Generating the model comparison table automatically.
- Confining Pi's file tools. The check reports reading outside the workspace; it does not
  prevent it.
- Hosted CI.
