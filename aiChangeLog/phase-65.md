# Phase 65: reference pictures for video

## What and why
A studio making several clips of one scene needs a character or prop to keep its look. MiniMax
H3's Ref2VA model takes reference pictures, and `sd-server` accepts them as `ref_images`;
Inferix did not pass them on.

Tried first with `sd-cli`: two reference pictures (a character and a prop) with the Ref2VA
model, 864x480, 56 frames, 20 steps. Both kept their look. The 32B text encoder already in use
has the vision part this needs.

Then through Inferix and `sd-server`: four reference pictures, 124 frames, 864x480, 20 steps.
All four kept their look over the clip (one detail, the moon on the fourth, was turned away
from the camera), in 468 s from submit to finished, with a peak of 15.9 GB of
16 GB video memory. The three refusals answered 400 and the model list showed the new limit.

## Files
- `src/config/media.rs`: `max_ref_images` under `[media.models.video]`, default 0.
- `src/server/media/video.rs`: the `ref_images` request field and `check_references`.
- `src/server/media/video_wire.rs`: sends `ref_images` to `sd-server`.
- `src/server/media/catalog.rs`: a video model reports `max_ref_images`.
- Tests in `media_tests.rs`, `video_tests.rs`, `video_wire_tests.rs`, `catalog_tests.rs`.
- `README.md`, `config.example.toml`: the request field and a Ref2VA model entry.

## Behaviour
- A model takes reference pictures only if `max_ref_images` is above 0.
- Refused with 400: more pictures than that, a picture that is not base64, or references
  together with `image` or `end_image`, which `sd-server` cannot combine.
- A reference model still works from a prompt alone.
- The prompt names the pictures `<Picture 1>`, `<Picture 2>` in the order sent.

## Assumptions and risks
- Reference video and reference audio are not exposed.
- Ref2VA is a second diffusion model of about 11 GB, so switching between the two H3 models
  reloads it.
