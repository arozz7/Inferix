# Phase 70: WinkyUpscaler on the processor

## Files
- Created: `src/server/media/winky_process.rs`, `scripts/media/winky.py`.
- Modified: `src/config/upscale.rs` and `src/config/mod.rs` (`WinkyConfig`),
  `src/server/media/upscale.rs` (the two models), `src/server/media/upscale_process.rs` (the
  one-at-a-time lock is shared), `src/server/routes/upscale.rs`, `src/server/media/catalog.rs`,
  `src/server/media/mod.rs`, their tests, `README.md`.

## Behaviour
- `POST /v1/images/upscale` takes `model=winky-fast` and `model=winky-detailed`, on the CPU only.
- Both are listed in the model list when `[media.upscale.winky]` is set.
- The default model is unchanged: Real-ESRGAN, or Kandinsky when that is the only other one.
- Unchanged without the new config section.

## Assumptions and risks
- The upstream repository is new. It is used at commit `8bde208`, from a local checkout.
- Compared with the other upscalers on generated pictures only.
- Live test on a separate copy of the server: both models at 2x and 4x, a transparent picture,
  a 1536 pixel picture, and the refusal of `device=gpu`.
