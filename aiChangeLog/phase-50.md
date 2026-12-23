# Phase 50: `mode: accompany` for music

## Why
The ACE-Step tutorial lists base-model tasks. `lego` was already `mode: add`; `complete` (a full
backing for a single track) was not offered. A test on our build showed it works.

## What changed
- `POST /v1/audio/music` accepts `mode: accompany` with one clip: the base model is asked for
  `task_type: complete` (50 steps, guidance 4), the prompt defaults to "full band accompaniment
  that fits the music", and the result is the backing alone, as long as the clip.
- Offered where `add` is (the XL model with the base file present); `bpm`, `time_signature` and
  `keyscale` are refused with it, as with other clip modes.
- XL SFT model downloaded and recorded; not wired in. README, `docs/music-tempo-test.md` and
  `docs/model-registry.md` updated.

## Files
| File | Change |
|---|---|
| `src/server/media/music_clip.rs` | `Mode::Accompany`, `Task::Accompany`, plan |
| `src/server/media/music.rs` | offered with the base model, default prompt, message |
| `src/server/media/music_process.rs` | base renderer, `complete` request |
| `*_tests.rs` (music, music_clip) | 3 new tests |
| `README.md`, `docs/music-tempo-test.md`, `docs/model-registry.md` | documentation |

## Assumptions and risks
- The result is described as the backing alone from one measurement (the bass line is not in the
  waveform); a backing for a vocal was not listened to.
- Untested with long clips; the base model needs the memory `add` needs.
