# Phase 49: tempo, time signature, key and style for music jobs

## Why
A test (`docs/music-tempo-test.md`) showed that a tempo written in a music prompt is ignored:
the composer picked 81 BPM for deep house whatever was asked. Setting `bpm` in the request
works within about 2%.

## What changed
- `POST /v1/audio/music` takes `bpm` (30 to 300), `time_signature` (`2/4`, `3/4`, `4/4`, `6/8`),
  `keyscale` (such as `A minor`, `Bb major`) and `style` (13 named styles). They go into the
  composer's request, which keeps them and plans the rest.
- Only for ACE-Step making a new track (no `mode`, or `mode: match`); refused for other models
  and modes, whose clip keeps its own tempo and key.
- `style` puts its description first in the prompt and supplies its tempo unless `bpm` is sent;
  a style alone is a valid request.
- The job reply repeats `bpm`, `time_signature`, `keyscale` and `style`; `/v1/media/models`
  lists `styles` and `controls` for each music model.
- README: new "Tempo, key and style" section; `replace` explained from the repaint test, and its
  misleading "flute solo" example replaced.
- Not added: `negative_prompt` (no measurable effect), a `complete` mode (works; for a later phase).

## Files
| File | Change |
|---|---|
| `src/server/media/music_meta.rs` (+ `_tests`) | New: `Meta` parsing and the composer's fields |
| `src/server/media/music_styles.rs` | New: the style table |
| `src/server/media/music.rs`, `music_process.rs`, `music_tests.rs` | request fields, checks, composer request |
| `src/server/media/catalog.rs` | `styles`, `controls` in the models listing |
| `src/server/routes/music.rs`, `music_upload.rs` | echo in the reply; `bpm` is a number in forms |
| `README.md`, `docs/music-tempo-test.md` | documentation and test results |

## Assumptions and risks
- Time signatures are sent as the composer writes them (`3` for 3/4, `6` for 6/8). Whether the
  audio follows 3/4 or 6/8 was not measured; only that the composer accepts them.
- The style tempos are starting points chosen from the genres' usual ranges; only the deep house
  tempo has been heard.
