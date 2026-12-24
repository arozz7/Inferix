# Phase 59: configurable guidance

## Behaviour
- New request field `guidance` (1 to 10) on `/v1/audio/music`, and a default `guidance = 4.0` in
  `[media.music.ace]`. With nothing set the renderer gets 4.0, as before.
- It applies to the jobs that render with the 50-step schedule: new tracks on `ace-step-xl-sft`, and the
  `add` and `accompany` modes. For the turbo models, MusicGen, Stable Audio and the other modes it is
  refused with a message that says where it applies.
- The reply echoes `guidance` (null where it does not apply); `/v1/media/models` lists `guidance` in
  `controls` for `ace-step-xl-sft` and for engines that offer `add`.

## Files
- `src/config/music.rs`, `src/config/mod.rs`: `guidance` setting, `DEFAULT_GUIDANCE`.
- `src/server/media/music.rs`: request field, `MusicJob.guidance`, `guidance_of` (range and where it applies).
- `src/server/media/music_process.rs`: the three places that sent 4.0 now send the job's value.
- `src/server/routes/music.rs`, `music_upload.rs`, `src/server/media/catalog.rs`: echo, form number, controls.
- Tests in `music_tests.rs` (default, override, setting, refusals, range). Docs: README, prompting guide.

## Assumptions and risks
- Only 4 and 7 were listened to (both fine on real music); values toward 1 or 10 were not tried.
