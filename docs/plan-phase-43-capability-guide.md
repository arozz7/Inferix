# Plan: a guide to what to use for every capability (phase 43)

Status: **approved 2026-12-20** with the decisions below. Built and merged: the image, music and
sound-effect measurements (blind rounds, recorded in `docs/model-registry.md`), the exporter
(`capabilities export`), the notes for every media family, `GET /v1/capabilities` and
`GET /v1/recommend`, and `docs/what-to-use.md`. Still to do: blind rankings for speech, video,
upscalers and 3D; stale detection for media files (phase D).

## Goal

A harness or app that connects to Inferix can ask one question, "for this job, what is
the best thing to use here, with which settings, and what will it cost?", and get an
answer from measured results. Today that works for text models only
(`GET /v1/models/recommend`, phase 41). The media side (image, edit, upscale, video,
speech, music, 3D and the rest) has a catalog of what exists (`GET /v1/media/models`) but
no measurements, no ranking and no settings advice.

## What exists

- Text: `/v1/models/profiles` and `/v1/models/recommend`, fed by the job, sweep and page
  tests (`docs/model-registry.md`).
- Media: `/v1/media/models` lists what is configured and what holds the GPU.
- Not covered by either: which image model suits which kind of picture, which upscaler
  for which input, how long each takes, how much video memory each needs, which
  settings (steps, guidance, size) are worth using.

## Design

**One vocabulary.** A capability is a short dotted name. Roles for text already exist
(coding agent, code reviewer and so on); media gets the same treatment:

| Group | Capabilities |
|---|---|
| Text | the seven existing roles |
| Image | `image.generate`, `image.edit`, `image.tileable`, `image.style` (LoRAs) |
| Image repair | `image.upscale`, `image.reflection-removal`, `image.background-removal`, `image.segment` (phase 42) |
| Video | `video.generate`, `video.upscale` |
| Audio | `speech.read-aloud`, `speech.voice-design`, `audio.sound-effect`, `audio.music`, `audio.stems`, `audio.notes` (phase 42) |
| 3D | `mesh.generate`, `mesh.check` |
| Search | `image.similarity` |

**Data flow** (same as phase 41, nobody edits the JSON by hand):

```text
media test results ──┐
(timing, memory,     ├─> export ──> capability-profiles.json ──> Inferix ──> GET /v1/capabilities
 owner's blind picks)│                                                       GET /v1/recommend?capability=...
curated notes ───────┘
```

**Endpoints** (same key and CORS rules as other `/v1` routes)

- `GET /v1/capabilities`: every capability Inferix could serve with what is set up on
  this machine now: the models behind it, whether each is available, loaded or would
  evict something, and the memory and time it costs. One call tells an app everything it
  can ask for.
- `GET /v1/recommend?capability=image.generate&prefer=quality|speed&...`: ranked
  candidates with a reason each, the recommended settings, and the cost of switching
  from what holds the GPU now. For text it forwards to the phase 41 route so apps learn
  one URL.
- No data: `{"configured": false}` with status 200, as before.

**A human page too.** The same data produces `docs/what-to-use.md`, so a person writing
a harness setup sees the same advice the API gives.

**Profile fields for a media model** (schema 2 adds `media` beside the text profiles):
capability list, measured seconds for a standard job (per size or per second of audio),
peak memory per device, recommended settings (steps, guidance, size, strength), owner's
blind-test rank per prompt kind, licence note (commercial use, attribution), caveats,
`status` (current, stale, untested).

## Phases and tasks

Tests come first in every task; each phase updates `aiChangeLog/phase-43.md`.

**Phase A: measure the image side** (harness only, no server change)
1. A media test stage in `scripts/eval` for `image.generate`: a fixed set of prompts
   (portrait, product on white, landscape, text on a sign, a hand holding an object, a
   game sprite sheet), same seed and size per model, saved with time and peak memory.
   Tests: prompt set loads, seeds fixed, a run writes the images and a timing row.
2. A blind stage like the page one: shuffled images, owner ranks, key read afterwards.
3. Run it on what is set up (flux2-klein-4b, ideogram-4.6-dev) and on the candidates
   from the registry once downloaded (Qwen-Image 2512, FLUX.2 [dev], Z-Image Turbo), and
   the MOSSFET VAE against the stock VAE on one model.
4. The same for `image.edit`, `image.upscale` (ESRGAN, Kandinsky SR, SeedVR2),
   reflection removal and background removal, each with a small fixed input set.
5. Quality is the owner's call. Where a score can be computed (for example upscale
   against a known original), record it as a second column.

**Phase B: the other media** (same shape, smaller sets)
6. Speech (Kokoro, Pocket, ZipVoice, Qwen3-TTS voice design), sound effects, music
   (ACE, MusicGen, MiniMax-Music3 if adopted), video (LTX, MiniMax): time, memory, blind
   rank by the owner.
7. Mesh generation and the mesh check.

**Phase C: serve it**
8. Schema 2 and the exporter for media profiles (Python, tests with made-up data).
9. Rust: read the media profiles, `GET /v1/capabilities`, the media branch of
   `GET /v1/recommend`. Tests with the example file; refuse stale data as phase 41 does.
10. `docs/what-to-use.md` generated from the data; README section; example file with
    made-up numbers; `docs/testing.md`.

**Phase D: keep it honest**
11. The upstream check from the registry also covers media model files: a changed file
    marks its profile `stale`.

## Order and risks

- Phase A first: it needs only GPU time and the owner's eyes, and it finds out which
  image models are worth keeping before anything is served.
- GPU tests run one at a time, and image runs must not overlap a text sweep.
- Quality ranking depends on one person's blind picks per prompt kind: record it as a
  signal, not a score, and say how many prompts it rests on.
- Licences differ (some models are non-commercial); the data carries the licence note so
  an app can filter, and Inferix does not hide models over it.
- Disk: new image models go on the large drive, not the one that is nearly full.

## Decisions (owner, 2026-12-20)

1. The capability vocabulary is right.
2. `GET /v1/capabilities` lists only what can run now on this machine. Where several
   models cover a capability, the answer carries the **top 3** only, ranked.
3. Image candidates to fetch: those with commercial licences first (Qwen-Image 2512,
   then others as found; ideogram-4.6-dev is `conditional`: commercial use is free below a revenue limit, per its card); research and personal-use models are welcome too. **Licence is a
   category in the data**: `commercial`, `conditional` (commercial with a condition such as a
   revenue cap or a naming rule), `research-personal` (non-commercial), `unknown`. An app filters on it; Inferix
   does not hide models over it. FLUX.2 [dev] is `research-personal`.
4. Image first, then the other media.

Downloads go to the large drive with a pinned revision, no token, and their sha256 goes in
`docs/model-registry.md` before the first test.

## Added 2026-12-20: edit tests (owner's note on Ideogram)

The owner's understanding, from the model's published description, is that Ideogram 4.6
is mainly strong at editing (changing one element and leaving the rest), at text in
pictures, at structured layout, and at high resolution. The first image round tested
generation only, so it says nothing about those strengths. Phase A therefore adds
`image.edit` and `image.text` runs, on every model that can do them:

- **Edit set:** start pictures from round 1, with fixed instructions: recolour one object,
  add an object, remove an object, change the words on the sign, and a chain of five edits
  in a row (to see drift). Same seed and the same input for every model.
- **Text set:** posters and signs with exact words, short and long.
- **What the sd.cpp build supports is checked first:** reference images, structured
  layout and the pixel-restore step are described for Ideogram's own pipeline and may not
  exist in `sd-server`. Claims from model descriptions are recorded as claims until a
  run shows them.
