# Phase 62: an end picture for video

## What and why
Twisted Studio asked to fix where a clip finishes (a gate fully open, a key in a hand) so the next
shot can start from a known place. `sd-server`'s `vid_gen` takes an `end_image` next to
`init_image`, and both video models here (MiniMax H3 FL2VA and LTX) can use it. Inferix sent only
the starting picture.

## Files
- Modified: `src/server/media/video.rs` (the `end_image` field, its checks, and `check_image` now
  names the field in its message), `src/server/media/video_wire.rs` (`end_image` in the body for
  `sd-server`), `src/config/media.rs` (`end_image_input`, default true),
  `src/server/media/catalog.rs` (`end_image_input` in a video model's entry), `README.md`.
- Tests: `video_tests.rs` (2 new), `video_wire_tests.rs` (1 new), `config/media_tests.rs` and
  `catalog_tests.rs` (the new field).
- `README.md` also now says what a failed job's `error` holds, as changed in phase 61.

## Behaviour
`POST /v1/video/generations` accepts `end_image`, a base64 picture. It must be sent together with
`image`, must decode to something, and is refused with a clear message when the model has
`end_image_input = false`. Without it nothing changes.

## Assumptions and risks
- Run on the GPU on 2026-12-28: `ltx-2.5`, `minimax-h3` and `minimax-h3-fast` each rendered the
  same start picture, prompt and seed with and without `end_image`. With it, the last frame showed
  the end picture's subject; without it, it did not. One seed and one pair of pictures. Between two
  unrelated pictures the `ltx-2.5` clip had a badly smeared middle frame.
- `sd-server` ignores `end_image` on a model that cannot use it, so set
  `end_image_input = false` for such a model.
- An end picture is required to come with a start picture, as `sd-cli`'s first/last-frame mode
  requires both.
