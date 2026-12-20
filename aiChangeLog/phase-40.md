# Phase 40: job tests (which tasks each model is good at)

## Files

Created:
- `scripts/eval/prompts/jobs/*.toml`: ten jobs (format, reasoning, injection, extraction,
  triage, summary, planning, tools, hallucination, narrative), each with an A and a B
  batch of different material.
- `scripts/eval/graders/job_checks.py`: the automatic checks (word and paragraph limits,
  raw JSON and keys, sentence starts, banned words, number lists, Markdown table rows,
  figure fidelity against the prompt, tool-call arguments, regex and line patterns).
- `scripts/eval/common/jobs.py`: loads job files strictly; tallies pass rates per model,
  job and batch; balanced accuracy for yes/no jobs with the always-no baseline; verdicts
  (good, weak, unsettled, incomplete) and the roles report.
- `scripts/eval/stages/jobs.py`: runs each case several times in fresh conversations with
  distinct seeds; a cut-off reply is never a pass.
- Tests: `test_job_checks.py`, `test_jobs.py`, `test_job_run.py`, `test_job_files.py`.

Modified:
- `scripts/eval/evaluate.py`: `jobs run`, `jobs report`, `jobs blind`.
- `scripts/eval/common/inferix.py`: `chat()` takes `extra` request fields (tools).
- `scripts/eval/graders/blind.py`: `copy_cases()` for replies graded by reading.
- `docs/testing.md`: new section "Jobs: which tasks the model is good at".

- Pages (single-file 3D scene, game, landing page): `scripts/eval/prompts/pages/*.txt`
  (three original prompts), `scripts/eval/stages/pages.py`, `scripts/eval/graders/page_check.py`
  (headless Chrome at desktop and phone size, screenshot measures with Pillow),
  `pages run|check|blind` in `evaluate.py`, `graders/blind.copy_pages()`,
  `tests/test_pages.py`, `tests/test_page_check.py`; Pillow pinned in `requirements.txt`.
- `jobs report --regrade` and `stages/jobs.regrade()` score saved replies again with the
  current job files; tool calls are now saved as `<case>.<run>.tools.json`.

- `review` job (planted bugs, false alarms) with the `findings` check; the job report now
  shows median tokens and seconds per attempt (`common/jobs.effort`).

- `images` stage: `images run` (six fixed prompts, fixed seed and size, optional `--lora`) and
  `images blind`; `common/manifest.py` now describes media models too (file names and sha256).
  Tests in `tests/test_images.py`.

## Behavior changes

None for the existing tests. New commands only.

## Assumptions and risks

- Automatic checks are strict on format but loose on quality: planning and narrative
  replies still need blind reading.
- Hallucination and some extraction checks look for phrases, so an unusual correct
  wording can fail. Read failures before trusting a low score.
- Two batches of three to seven cases each are small samples; the `unsettled` verdict
  exists to flag results that depend on the batch.
