# Phase 61: say why a job failed

## What and why
Twisted Studio asked for the reason a job failed instead of "see the server log", so its app can
tell the user what to do. Twelve places said that. Now a failed job names one of four causes a
client can act on, and still says "see the server log" when the cause is not one of them.

| Cause | What the client is told |
|---|---|
| out of memory | try a smaller size or fewer frames, or retry when other jobs have finished |
| a model file missing or unreadable | ask whoever runs the server to check the model paths |
| a media tool crashed | this can pass on a retry (the FFmpeg crash seen on 2026-12-25) |
| the time limit | try a shorter or smaller job |

The cause is read from the error chain and from the last line a program printed. Only a fixed
sentence per cause reaches the client; the tool's own words, which can hold paths, stay in the log.

## Files
- New: `src/server/media/failure.rs` (`classify`, `reason`, `last_line`, `Cause`) and
  `failure_tests.rs` (8 tests).
- Modified, programs that failed with "see the server log": `child_run.rs`, `cutout_process.rs`,
  `upscale_process.rs`, `similarity_process.rs` now put the program's last output line (cut to 200
  characters) in the error, through `last_line` (the same three lines were repeated four times).
- Modified, video: `video_wire.rs` (a failed `sd-server` job keeps a `Cause`, not its words),
  `video_run.rs` (the error carries a fixed phrase for the cause), and their tests.
- Modified, routes: `video.rs`, `video_upscale.rs`, `music.rs`, `stems.rs`, `mesh.rs`,
  `voice_design.rs`, `notes.rs` use `failure::reason` in place of the fixed `FAILED` text.

## Behaviour
A failed job's `error` field, and the notes error body, read for example
`video generation failed: it ran out of memory; try a smaller size or fewer frames, ...`.
An unknown cause still reads `<job> failed; see the server log`.

## Assumptions and risks
- The phrases that name a cause were taken from messages seen in use and in the `sd-server` docs.
  A cause that is worded differently falls back to the old message, never to a wrong one.
- "Out of memory" is checked first, so a crash whose message also mentions memory is reported as
  that.
- The error chain now holds a program's last output line; it goes to the log only.
