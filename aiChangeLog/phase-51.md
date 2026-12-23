# Phase 51 - `ace-step-xl-sft` model

A second XL sound for new tracks. In listening, SFT sits higher in frequency and turbo lower;
both are clear. The turbo model stays the default.

## Changes
- `src/config/music.rs`: `[media.music.ace] xl_sft` (default `acestep-v15-xl-sft-Q8_0.gguf`).
- `src/server/media/music.rs`: `Engine::AceXlSft`, name `ace-step-xl-sft`, offered when the LM and
  the SFT file are there; listed after `ace-step`, so it is never the default. Takes lyrics and
  the same modes as `ace-step-xl`.
- `src/server/media/music_process.rs`: `xl_renderer` picks the SFT file for this engine (add and
  accompany still use the base model); the render request gets 50 steps, guidance 4.0, shift 1.0.
- Tests in `music_tests.rs`; README table rows.

## Measured (3 tracks, same plan and seed, turbo vs SFT)
Tempo identical (planner decides); SFT up to 27% quieter; no objective winner. Judged by ear by
the user: different character, both good.

## Steps check
Same SFT model and plan at 8, 50 and 100 steps: 8.7 s, 10.1 s, 13.2 s, and the audio differs
(8 vs 50: 93%, 50 vs 100: 9%), so the step setting takes effect and 50 is close to converged.
The small time gap is the GPU being fast, not the setting being ignored.

## Risks
- Repaint and cover on this model use the same 50-step settings.
- Not run through a live Inferix before merge; the render path is the same as `ace-step-xl`.
