# Plan, phase 42: pick masks by click or name, and finish the note renderer

**Status:** scope approved by the user on 2026-12-19 (decisions below). Part B slice 1 (drums
and rendering without a recording) is built and merged (PR #60). The Part A spike has run: see
"Spike results" below. Everything else is still to do. The Part A endpoint is built only if the
spike shows the model works and its licence allows serving it.

Origin: two optional requests from an app that uses Inferix (2026-12-17 and 2026-12-19),
plus an audit of what else the notes endpoints lack.

## Part A: segmentation (pick a mask by click, box, name or mode)

### What exists
- **Background removal** is served now (`[media.background]`, BiRefNet-lite, ONNX). It covers
  the request's `background` and `subject` modes.
- **SAM 3** is installed on this machine in another tool's folder: a 3.4 GB Hugging Face
  model, a Python venv with a small helper script that takes names and writes one grey
  mask PNG per instance plus a JSON answer. It runs in half precision on the GPU as a
  process of its own per request. Its licence is the Meta "SAM License": commercial use
  allowed, not redistributable. We would point at the same weights; we would not copy
  the folder or ship the weights.
- The existing mask format (`/v1/images/edits`): a PNG the size of the picture,
  transparent where the model may draw.

### What is not known yet (to check before building)
1. Whether SAM 3 as installed takes a **point or a box** as well as a name. Its helper only
   does names today. The model family has visual prompts, but this must be confirmed in
   its documentation and with a test, not assumed.
2. VRAM while it runs and how long a request takes (measure on the 4070 Ti Super; the
   image models borrow the GPU from the language model, and so would this).
3. Whether the licence allows serving masks to other apps. Read the licence text first.

### Proposed endpoint
`POST /v1/images/segment`, multipart:

| Field | Description |
|---|---|
| `image` | required |
| `point` | `x,y` in pixels (repeatable; `label=1` for in, `0` for out) |
| `box` | `x0,y0,x1,y1` |
| `name` | a text name ("the knight's helmet") |
| `mode` | `subject` or `background` (BiRefNet; no GPU borrow) |
| `output` | `edit-mask` (default: transparent where the object is, ready for `/v1/images/edits`), `matte` (white where the object is), or `json` (all instances with scores and bounding boxes) |
| `grow` | pixels to expand the mask, default 8: edits need room around the object |

Exactly one of `point`/`box`, `name` or `mode` per request. The reply says which model
made the mask and records its licence and `commercial_use`, as the other media endpoints
do. The mask is never used to change pixels; it only selects them.

### Tasks (tests first)
1. Read the SAM licence; run the helper by hand on three pictures; record VRAM and time.
   Decide the prompt types it supports. (Spike, no code in the repo.)
2. Config `[media.segment]` (`python`, `weights`, `script`, `timeout_secs`), with tests for
   defaults and missing paths.
3. A small script in `scripts/media/` (our own, not a copy of the other tool's helper) that
   takes the prompt and writes masks.
4. Rust route, request validation (one prompt type; point and box inside the picture),
   process runner that borrows the GPU like the image models, and error mapping.
5. `grow` and `edit-mask` conversion, with golden-image tests on small generated pictures.
6. `/v1/media/models` lists the segmentation model, its licence and its memory.
7. README section, `docs/testing.md` smoke test, `aiChangeLog/phase-42.md`.

### Optional extra: `sizes` on `/v1/media/models`
Each image model lists the sizes it accepts (or a minimum, maximum and step), so an app can
grey out presets. Needs the allowed sizes per model in config (some already limit pixels for
video). Small; one test per model type.

## Spike results (2026-12-20): Part A tasks 1 and the open questions

Run by hand on three pictures (a 2667x4000 bird, a 1024x768 dog, a 1024x1024 mug), half precision on
the RTX 4070 Ti Super, Hugging Face `transformers` 5.20.2.

1. **Prompt types.** The installed copy supports all of them, from the same weights folder:
   `Sam3Model` takes a **name** and also **box** prompts, and `Sam3TrackerModel` takes **point**
   (click) prompts and boxes. So clicks do **not** need SAM 2.1 as a second install.
2. **Memory and time.** The name and box model peaks at 3.1 GiB and the tracker at 1.9 GiB
   (they were run one after the other). After the weights are in memory a 1024-pixel mask takes
   0.15 s by name or box and 0.12 to 0.28 s by click. Loading took 63 s the first time the 3.4 GB
   file was read from disk and 3 to 5 s afterwards. The first request on the 2667x4000 bird took 80 s
   (warm-up); the next took 0.6 s. As a process of its own per request, as the helper does it,
   every request would pay the load.
3. **Quality (three pictures, so a signal).** A box around the object gave a mask that matched the
   named mask at 0.98 (bird), 0.99 (dog) and 1.00 (mug) intersection over union. A click near the
   object's centre matched at 0.96 (bird) and 0.99 (mug). On the dog the click landed on the black
   harness strap and the model correctly outlined the strap (0.9% of the picture): **a click names
   a part, and a single answer may be the part and not the whole.** The endpoint should return
   several candidates from part to whole (the tracker's `multimask_output`) and let the app pick;
   not tested yet.
4. **Licence.** The Meta SAM License (updated 19 November 2025) grants a worldwide, royalty-free
   licence to use, reproduce, distribute and modify the SAM Materials, with no revenue limit and no
   restriction on what the masks are used for. Conditions: anyone you give the weights to gets the
   licence text; no reverse engineering; compliance with trade controls and privacy law; and no use
   for ITAR items, military or warfare, nuclear, espionage or weapons. Category: `conditional`
   (commercial use allowed, with a field-of-use limit). The weights are not copied into this
   repository.

**Decision for the endpoint:** one process per request would pay a 3 to 63 s load each time; a
long-lived worker that keeps the model in memory would answer in about a fifth of a second, but must
give the GPU back for chat and image jobs like the other media models. Design that before building.

## Part B: note renderer

### Requested
1. **Drum kit** in `/v1/audio/notes`.
2. **Render without a recording.**

### Findings from reading the code and README (not tested)
Both endpoints work as documented. Gaps in what the renderer can do:

| # | Gap | Today | Suggestion | Priority |
|---|-----|-------|------------|----------|
| 1 | Drums | `scripts/media/notes.py:95` selects bank 0 on channel 0, so General MIDI percussion (bank 128) cannot play | `instrument=drums` (or `drum-kit`, plus kit numbers); select bank 128 and map pitches to the GM drum map | high (requested) |
| 2 | No recording | `audio` is required; an app uploads silence | `audio` optional; then `length` (seconds) is required, and `start`/`end` default to the whole length; level is set from velocity, not from the music | high (requested) |
| 3 | Pitch bends and sustain | Basic Pitch hears bends, but the notes carry only pitch and velocity, so bends are dropped on the way out and back | return optional `bends` per note and accept them in render, or document the loss | medium |
| 4 | Tempo and bars | Times are seconds; a piano roll needs beats | an estimated `bpm` and `downbeats` in the `/v1/audio/midi` reply (librosa is already in the venv) | medium |
| 5 | Several instruments at once | one `instrument` per request | accept `tracks: [{instrument, notes}]` and mix them | medium |
| 6 | No list of instrument names | the error message names 20; the full GM list is in the README only | `GET /v1/audio/notes/instruments` with GM names, groups and the drum kits | low |
| 7 | MIDI in | notes come as JSON | also accept a `.mid` file in `notes` | low |
| 8 | Output sample rate | fixed 48 kHz stereo | optional `rate` (44.1 or 48 kHz) | low |
| 9 | One SoundFont | one configured file | a `soundfont` name from a configured list | low |
| 10 | Limits | 20,000 notes, 10 minutes | state them in the reply of `/v1/media/models` | low |

Drums and no-recording are the two the app asked for; I suggest doing them together, since
a drum loop with no recording is the obvious combined use. The medium items are worth
asking the app about before building. The low ones can wait.

### Tasks (tests first)
1. Python: render test with a bank-128 program (a short click track), checking that audio
   comes out and that the GM drum map names land on the right pitches. Needs the
   SoundFont to carry a drum kit; GeneralUser GS does.
2. Rust: `program_for` learns `drums` and kit names; `Replay` carries a bank; tests for
   validation (drums with `pitch` outside the drum range, `length` missing without audio).
3. Rust: optional `audio`, `length`; build an empty `Pcm` of that length; `start`/`end`
   default; skip the level-matching step when there is no recording. Tests: the output length
   equals `length`, and a request with neither `audio` nor `length` is a 400 naming both.
4. README and `docs/testing.md` updates, `aiChangeLog/phase-42.md`.
5. Then, one at a time and each with its own approval: bpm and downbeats, multi-track,
   instrument list.

## Order, effort and risks

| Step | Size | Risk |
|------|------|------|
| B1 drums + B2 no-recording | about a day | the synth library's bank 128 handling is unconfirmed; test first |
| A spike (licence, prompts, VRAM) | half a day | SAM 3 may not take clicks; if so, click prompts need SAM 2.1 (a second install) |
| A endpoint | two to three days | GPU memory: SAM 3 plus a loaded language model on a 16 GB card |
| `sizes` field | an hour or two | none |

## Decisions (user, 2026-12-19)
1. Drums and no-recording go first, together, as the first slice.
2. For clicks and boxes: if SAM 3 cannot take them, add SAM 2.1 as a second model.
3. All the medium items are in scope: pitch bends, tempo and bars, several instruments.
4. The optional `sizes` field is in the same phase. The low-priority notes items (instrument
   list, MIDI file input, output rate, SoundFont choice, limits in the models listing) are
   also in scope, after the medium ones, each as its own small slice.

Resulting order: B1 drums + B2 no-recording; A spike; `sizes`; B medium items one at a time
(bpm and downbeats, multi-track, bends); B low items; A endpoint (and SAM 2.1 if the spike
says it is needed).

## Not in this plan
Training or fine-tuning any model. Copying the other tool's SAM files or helper. Changing
what the existing note endpoints return.
