# Phase 39: model registry and optimization history

## Files

Created:
- `docs/model-registry.md`: every model tried, sha256 of the files we ran, source
  revision, llama.cpp build, settings, results, verdict, and upstream changes since.
  Backfilled from the existing results folders and notes (Qwen4, Qwen3.8-27B, Inkling 2
  Mini, LFM3, Granite 4.2, Flash-Next) plus Muse-Glimmer and NemoChonk.
- `docs/optimization-history.md`: every speed or memory technique tried, with model,
  build, date, result and verdict, ideas not yet tried, and hypotheses about llama.cpp.
- `scripts/eval/upstream.py`: compares local model files with the public Hugging Face
  listing (`same`, `changed`, `not listed`, `no file`). No token is used.
- `scripts/eval/tests/test_upstream.py`.

Modified:
- `scripts/eval/common/manifest.py`: new `model_files()` and `file_digest()`; each run's
  manifest now has `sha256` for the model file, its other parts and its projector. Hashes
  are cached in `hash-cache.json` in the results folder, keyed by size and modified time.
- `scripts/eval/evaluate.py`: passes the cache to the manifest builder.
- `scripts/eval/tests/test_manifest.py`: tests for the cache and for split models.
- `docs/testing.md`: points to the registry, the history and the upstream check; asks
  for a one-card and a two-card run.

## Behavior changes

- The first run for a model hashes its files once (a few minutes for a 50 GB model);
  later runs reuse the cached hash while size and modified time stay the same.

## Assumptions and risks

- Backfilled entries for models downloaded before 2026-12-19 have no recorded source
  revision, only the checksum. Two files (Qwen4 part 1, Qwen3.8-27B Q6_K_M) were found to
  differ from what Hugging Face lists now; the earlier results belong to the older files.
- The Hugging Face listing is read without a token and may change shape.
