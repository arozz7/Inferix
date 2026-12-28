# Phase 66: carry on from an earlier clip

## What and why
A studio building a longer scene needs each clip to follow from the one before, with the same
place, characters and action. Two ways were tried by hand first:

- MiniMax H3's Ref2VA model, shown the earlier clip as a reference video with its sound: the
  scene, character and prop stayed and the action went on, with a small jump at the join.
- The stock `sd-cli` continuation script, which carries latent frames over (with the FL2VA
  model): the second clip cut to a different scene. Not investigated.

The first one works through `sd-server` (`ref_videos`, `ref_video_audios`), so it is what
this phase uses.

Then through Inferix: a 56-frame clip with two reference pictures, continued by job id with 124
new frames. Both finished, with a peak of 15.7 GB of 16 GB video memory; the continuation took
488 s. The second clip followed the first, with the expected small jump at the join.

## Files
- `src/server/media/video_continue.rs` (new): checks the request, looks up the job, and takes
  the end of the clip apart with `ffmpeg`. Tests in `video_continue_tests.rs`.
- `src/server/media/video.rs`: the `continue_job`, `continue_video` and `continue_frames`
  fields.
- `src/server/media/video_wire.rs`: `add_reference`.
- `src/server/routes/video.rs`: looks the clip up when the request arrives and reads it
  before the GPU is taken.
- `src/server/media/catalog.rs`: video models report `continue_clip`.
- `video_upscale_process.rs`: `Folder::path`, so the temporary folder can be shared.
- `README.md`.

## Behaviour
- Only reference models (`max_ref_images` above 0) with `ffmpeg_path` set.
- Refused: both sources, `continue_frames` alone or off the frame rule, a clip that is not
  WebM, Ogg or MP4, an unknown (404), unfinished (409) or dropped (410) job, or `image` /
  `end_image` with it.
- An upload may be up to 720 frames long; only its end is shown to the model.
- A clip without sound is continued without it.
- `ffmpeg` is told the container found from the file's bytes and may open only that file.

## Assumptions and risks
- Not frame-exact.
- The request size limit (64 MB) bounds `continue_video`.
