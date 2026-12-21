# Phase 42: pick masks by click or name, and finish the note renderer

## Slice 1 (done): drums and rendering without a recording

Requested by an app that uses `/v1/audio/notes` (plan: `docs/plan-phase-42-segmentation-and-notes.md`).

### Files

- `scripts/media/notes.py`: `render` reads an optional `bank` (0 = General MIDI instruments,
  128 = drum kits) and selects it with the program.
- `src/server/media/notes_patch.rs`: `Voice` (bank and program), `voice_for` (replaces
  `program_for`; knows `drums`, `drums-room`, `drums-power`, `drums-electronic`, `drums-jazz`,
  `drums-brush`, `drums-orchestra`), `check_drum_pitches` (27 to 87), `blank` (silence of a given
  length, 48 kHz stereo, 0.1 to 600 s).
- `src/server/media/notes_process.rs`: `render` takes a `Voice` and sends `bank` and `program`.
- `src/server/routes/notes.rs`: `audio` is optional; `length` plays the notes over silence;
  `start` and `end` default to the whole length with no recording; `source_of` decides which of
  `audio` and `length` is meant; `Fields` gained `optional_seconds` and `has`.
- Tests: `notes_patch_tests.rs` (drum voices, kit names, drum pitch limits, blank length and limits,
  notes over silence keep their level), `routes/notes.rs` (source choice, optional seconds),
  `scripts/media/tests/test_notes_render.py` (6 tests with a real SoundFont).
- README: the `/v1/audio/notes` table, a Drums section; `docs/testing.md` section 8.

### Behavior changes

- `/v1/audio/notes` accepts `instrument=drums` (and the other kit names) and a request with no
  `audio`. Requests with a recording behave exactly as before.
- The error for an unknown `instrument` now also lists the drum kit names.

### Assumptions and risks

- The synth library's bank 128 handling was checked by hand and by the Python tests with
  GeneralUser GS; another SoundFont without a drum bank would play silence for drum requests.
- With no recording there is no level to match, so the notes keep the SoundFont's level.

## Slice 2 (done): `sizes` on `/v1/media/models`

- `src/config/sizes.rs` (new): `SizeLimits` (`[media.models.sizes]`: `min_side`, `max_side`, `step`,
  `max_pixels`, `presets`) with `allows` (the reason in words), `check` (startup) and `describe`.
- `MediaModel.sizes`; `MediaConfig::check` refuses limits that contradict each other or presets
  the limits would refuse; `images.rs` checks every generation and edit against the model's
  limits; `catalog.rs` lists `sizes` for every image model (the server-wide limits when the
  table is absent).
- Tests: `config/media_tests.rs` (defaults, reading the table, refusals with reasons, startup
  checks), `catalog_tests.rs`, `images_tests.rs`.
- README: "Picture sizes" section and the `/v1/media/models` example.

Behavior change: none without a `[media.models.sizes]` table; the catalog entry of an image model
gains a `sizes` object.

## Slice 3 (done): tempo, beats and bar lines in `/v1/audio/midi`

- `scripts/media/notes.py`: `estimate_tempo` (librosa): bpm from the mean beat spacing (the
  tracker snaps beats to whole frames, so a single gap is up to 2% off), the beat times, and the
  downbeats as every fourth beat from the loudest of the four positions. `transcribe` now writes
  `{"notes": [...], "tempo": {...} or null}`; a failed or impossible estimate gives `null`.
- `notes_process.rs`: `Tempo`, `read_transcript`; `Heard` carries the tempo.
- `routes/notes.rs`: `midi_body` adds `tempo` to the reply.
- Tests: `scripts/media/tests/test_notes_tempo.py` (5: tempo of a click track, beats on the
  clicks, bars on the accent, bars four beats apart, silence and short clips), three in
  `notes_process.rs` and one in `routes/notes.rs`.
- README: the `tempo` object and its limits.

Behavior change: the `/v1/audio/midi` reply gains a `tempo` field; `format=mid` is unchanged.

Tried on generated music: a tavern tune 86.6 bpm, a boss track 116.2, with bar lines four beats apart; a calm piano track came back at 142 bpm, probably double its felt tempo.

Risks: the bar lines are a heuristic (four beats, loudest position). A dedicated downbeat model
would do better but is not in the notes environment.

## Slice 4 (done): `POST /v1/images/segment`, selecting things in a picture with SAM 3

- `scripts/media/segment_worker.py`: a small HTTP server that keeps SAM 3 loaded (the model for
  names at start, the tracker for clicks and boxes on first use) and answers with masks the size
  of the picture, best first; a name gives every instance above the threshold, a click or a box
  gives three candidates from the part to the whole. Offline; masks only.
- `src/config/segment.rs`: `[media.segment]` (`python`, `weights`, `worker`, `internal_port`
  7436, timeouts, `max_instances`, `threshold`); `MediaKind::Segment`; `SEGMENT_MODEL`.
- `src/server/media/segment_process.rs` (the worker as a child server), `media_process.rs`
  (the `Segment` process and `segment_holder`), so the GPU slot keeps the model loaded between
  requests and gives the GPU back to chat after the quiet period.
- `src/server/media/segment.rs`: request checks (one of name, box or point; points and boxes inside
  the picture; output, grow, candidate), the worker request, reading its answer, choosing the mask,
  growing it as an exact disc (Euclidean distance transform), and the edit-mask and matte PNGs.
- `src/server/routes/segment.rs`: the route. 404 until configured, 400 for a bad request, 422 when
  nothing is found; the PNG carries `X-Model`, `X-License`, `X-Instances`; `output=json` returns every
  candidate with score, box, area and matte, the model, `license` and `commercial_use`.
- `/v1/media/models` lists `sam3` (type `segment`, prompts, outputs, licence).
- Tests: 22 Rust (`segment_tests.rs`, `config/segment.rs`, `catalog_tests.rs`) and 6 Python
  (`test_segment_worker.py`: 4 for the helpers, 2 that run the real model when
  `INFERIX_TEST_SAM3` names the weights: a box and a click on a synthetic disc).
- README: "Selecting things in a picture", the `[media.segment]` reference, endpoint row, features.

Behavior change: a new endpoint and catalog entry, only when `[media.segment]` is set.

Assumptions and risks: SAM 3's weights are not in the repository (Meta SAM License, see the
registry). The masks match the picture's stored pixels, so a photo with an EXIF rotation must be
turned upright first. The second model (clicks and boxes) adds about 2 GiB of video memory once
loaded. Box and click candidates depend on the model's own ranking.

## Slice 5 (done): several instruments in one `/v1/audio/notes` request

- `notes_patch.rs`: `Part` (a voice and its notes), `parts_of` (one instrument as `notes` +
  `instrument`, or `tracks`, never both; at most 16 tracks and 20,000 notes in all; mistakes name
  the track), `check_notes` shared with `parse_notes`.
- `routes/notes.rs`, `notes_process.rs`: `Replay` carries `parts`; the render request to the script
  is always `{rate, frames, tracks: [{bank, program, notes}]}`, each track's notes cut to the
  window separately.
- `scripts/media/notes.py render`: one synth channel per track (also accepts the old single form).
- Tests: five in `notes_patch_tests.rs`; two Python tests (mix keeps each instrument; one track
  equals the single form, sample for sample).
- README: `tracks` row and "Several instruments".

Behavior change: none for existing requests.

## Slice 6 (done): instrument list and the SAM 3 rating

- `GET /v1/audio/notes/instruments` (`routes/notes.rs`, `notes_patch.rs::instrument_list`): the 128
  General MIDI programs with group and short alias, the drum kits and the drum pitch range; 404
  when note editing is not set up. One test.
- `capability-notes.toml`: `image.segment` (sam3, `conditional`, 0.2 s once loaded);
  `docs/what-to-use.md` regenerated; README capability list.

Behavior change: a new route; nothing existing changes.

## Slice 7 (done): `mode=subject|background` on `/v1/images/segment`

- `segment.rs`: `Prompt::Subject` and `Prompt::Background` (the `mode` field, a fourth kind of
  prompt, refused together with the others and with `candidate`), `subject_found` (the cut-out's
  transparency, cut at half, inverted for the background), words for "no subject" and "no background".
- `routes/segment.rs`: a `mode` request goes to the background-removal model (`Rembg`, CPU) and
  never to SAM 3; the 404 names whichever part is missing; `X-Model` is `birefnet-lite` and
  `X-License` `MIT` for these.
- Tests: three in `segment_tests.rs` plus the request rules.
- README: the `mode` row and notes.

Behavior change: none for name, box and click requests.

## Slice 8 (done): the rest of the notes items

- Limits and choices in `GET /v1/media/models`: the notes entry gains `limits` (notes, tracks,
  bends, bend range, audio seconds, MIDI bytes), `sample_rates` and `soundfonts`.
- `sample_rate` on `/v1/audio/notes` (`notes_rate.rs`): 22050 to 48000 Hz, converted with ffmpeg
  after the splice.
- `soundfont` on `/v1/audio/notes`: `[media.music.notes.soundfonts]` names more SoundFonts
  (`NotesConfig::soundfont_named`); `default` is `soundfont`.
- `midi` on `/v1/audio/notes`: a MIDI file read by `notes.py midi` (pretty_midi) into `tracks`;
  parts become tracks, drum parts the `drums` kit, drum notes outside the GM map are dropped.
- Pitch bends: `Note.bends` (semitones at evenly spaced moments over the note). `transcribe`
  returns them for notes that bend by half a semitone or more and have nothing else sounding;
  `render` moves the channel's pitch wheel (range 12 semitones) and centres it afterwards. Drums
  are not bent. The MIDI file written by `/v1/audio/midi` has no bends.
- Refactor: the instrument and drum-kit tables moved from `notes_patch.rs` to `notes_voices.rs`
  (`Voice`, `voice_for`, `check_drum_pitches`, `instrument_list`); `notes_patch` re-exports them.
- Tests: Rust for bends, rates, SoundFont names, limits; Python for bend pitch (an FFT of the
  rendered note), bends of the transcriber, and reading MIDI files.

Behavior change: none for requests that use none of the new fields; the notes reply of
`/v1/audio/midi` can have `bends` on notes.

## Still to do (see the plan)

Phase 42 has nothing left. Ideas, not planned: bends for overlapping notes (a channel each), bends in the MIDI file.

## Docs follow-up

README: the `/v1/media/models` section now describes the notes entry (`limits`, `sample_rates`,
`soundfonts`), so an app can read what a request may hold and choose.

## Docs follow-up: background removal in the catalog

- `GET /v1/media/models` now lists `birefnet-lite` (type `background-removal`, MIT, `devices`
  `["cpu"]`, `segment_modes`) when `[media.background]` is set up. Before, an app could not
  tell that it was there or that `mode=subject|background` worked.
- The model name and licence moved to `src/config/background.rs` (`BACKGROUND_MODEL`,
  `BACKGROUND_LICENSE`); `routes/segment.rs` and the catalog both use them.
- The README names the `background-removal` and `segment` types.
