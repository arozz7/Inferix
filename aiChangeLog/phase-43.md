# Phase 43: a guide to what to use for every capability

## Done

- **Exporter:** `scripts/eval/common/capabilities.py` turns curated notes
  (`scripts/eval/capability-notes.toml`) into `capability-profiles.json` (schema 1) and
  `docs/what-to-use.md`; `capabilities export` command; 11 tests. Checks: capability in the
  vocabulary (which gained `image.text`), licence in the four categories, a basis for every
  candidate, no model twice, no local paths. List order is the rank.
- **Server:** `[profiles] capabilities_file`; `GET /v1/capabilities` (what can run now, top 3 per
  capability) and `GET /v1/recommend?capability=...` (licence filter, prefer quality or speed,
  limit; `?task=` answers as `/v1/models/recommend`). A model counts as set up when
  `/v1/media/models` offers it (so upscalers, speech, music and 3D count, not only
  `[[media.models]]`). 16 tests in `capabilities/` and `routes/capabilities.rs`.
- **Notes for 14 capabilities:** `image.generate`, `image.edit`, `image.text`, `image.upscale`,
  `image.reflection-removal`, `image.similarity`, `video.generate`, `video.upscale`,
  `speech.read-aloud`, `audio.music`, `audio.stems`, `audio.notes`, `audio.sound-effect`,
  `mesh.generate`. Image, music and sound-effect rankings come from blind rounds read by the
  owner; the others rest on recorded measurements and say so in their basis.
- Docs: README sections "Choosing what to use for a capability" and "Choosing an image model",
  `config.example.toml` `[profiles]` block, `docs/testing.md` section 8.

## Still to do

- Blind rankings for speech, video, upscalers and 3D (their entries say "no blind ranking").
- Stale detection for media files (phase D of the plan).
- The sprite sheet in one picture failed on every model tested; see the registry.

## Assumptions and risks

- Rankings rest on one person's blind picks, a few prompts per kind, one picture each.
  Every candidate carries its basis so a reader can judge.
- Model names in the notes must match `[[media.models]]` names in the config; a name that
  is not configured is left out by the server, not an error.
