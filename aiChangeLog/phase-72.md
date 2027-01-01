# Phase 72: Kandinsky ImageSR Flash as a choice

## Files
- Modified: `src/config/upscale.rs` (`flash_model_dir`), `src/server/media/upscale.rs`,
  `src/server/media/kandinsky_process.rs`, `src/server/routes/upscale.rs`,
  `src/server/media/catalog.rs`, their tests, `README.md`.

## Behaviour
- `POST /v1/images/upscale` takes `model=kandinsky-imagesr-flash` when
  `[media.upscale.kandinsky] flash_model_dir` is set, and the model list shows it.
- The default model is unchanged. Unchanged without the new setting.

## Assumptions and risks
- Flash runs on the same upstream program as the full model; only the weights folder differs.
