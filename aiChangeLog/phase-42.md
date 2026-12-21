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

## Still to do (see the plan)

SAM 3 spike, the `sizes` field, the medium notes items one at a time (bpm and downbeats, several
instruments, pitch bends), the low items, and the segmentation endpoint.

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
