# Phase 47: every sound in a SoundFont can be played

## Why
Note editing reached only bank 0 of a SoundFont: the 128 General MIDI programs and 7 drum kits,
one sound per instrument. The two SoundFonts in use hold far more (GeneralUser GS: 287 presets
and 13 drum kits; FluidR3 GM: 189 presets and 31 drum kits), such as tine and FM electric pianos,
acid, techno and FM basses, square and saw leads, and 808/909, dance and effects kits.

## What changed
- `notes_presets.rs` (new): reads a SoundFont's preset list (`phdr`) without loading its samples.
  `Catalog` has `has`, `named` and `listing`. Presets outside bank 0 to 128 or program 0 to 127
  are left out.
- `instrument` takes `bank:program` (`8:38`, `128:25` for a drum kit) and a preset name in any
  case, as well as the old names and program numbers. `voice_in` resolves it against the
  SoundFont the request chose.
- A preset the chosen SoundFont lacks is a 400 (before, a missing drum bank played silence).
- `GET /v1/audio/notes/instruments` adds `soundfonts` (every preset of each SoundFont with `id`,
  `bank`, `program`, `name`, `group`, `kind`) and the filters `soundfont`, `group` and `kind`.
  The existing fields are unchanged.
- `parts_of` takes the catalog as its first argument.

## Files
| File | Change |
|---|---|
| `src/server/media/notes_presets.rs` | New: preset reader and `Catalog` |
| `src/server/media/notes_presets_tests.rs` | New: 9 tests with a built SoundFont |
| `src/server/media/notes_voices.rs` | `voice_in`, `group_of`, `bank:program`, message |
| `src/server/media/notes_patch.rs`, `notes_patch_tests.rs` | `parts_of` takes the catalog |
| `src/server/routes/notes.rs` | catalog per request, listing and filters |
| `README.md` | Choosing an instrument, `instrument` row |

## Assumptions and risks
- The preset list is read on each request (a few hundred bytes of seeks and about 10 KB); there
  is no cache, so a replaced SoundFont file is seen at once.
- Two presets with the same name resolve to the lowest bank; use the `id` to be exact.
- Not done here (planned): more SoundFonts (phase B) and `style` words for `mode: add` (phase C).
