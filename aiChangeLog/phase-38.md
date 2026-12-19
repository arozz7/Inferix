# Phase 38 — image generation, borrowing the GPU

Part 1: `POST /v1/images/generations` through stable-diffusion.cpp's `sd-server`, with
llama-server unloaded while an image model is on the GPU. Editing, speech, sound effects
and `/v1/media/models` come later.

## Why one model at a time
The default language model is split across both cards, so the 16 GB card has no room
for an image model next to it. Inferix swaps instead.

## Behaviour
- An image job waits for the chat reply in progress, stops llama-server, starts
  `sd-server` and keeps it for later jobs. Jobs run one at a time, in order of arrival.
- While jobs are waiting or running, and for `quiet_period_secs` (60) after the last one,
  chat requests get 503 with `Retry-After`. The first chat request after that starts the
  language model again (the one it names, if configured) and also gets 503.
- If `sd-server` does not start, if the first job on a newly started image model fails,
  or if `sd-server` dies during a later job, llama-server is started again.
- `POST /v1/admin/load` and `/v1/admin/restart` take the GPU back first, waiting for a
  running job.
- `/health` and `/v1/admin/status` report `image_model`; health stays `ok` while
  llama-server is stopped for it.
- Image requests: `prompt`, `model`, `size`, `n`, `steps`, `seed`, `negative_prompt`,
  `guidance_scale`, `response_format` (`b64_json` only). The last two before it are
  reported in `ignored` unless the model sets `accepts_guidance`.
- `/v1/admin/restart` now uses the same swap path as a model switch, so a failed restart
  is retried once with the same settings.

## Files
- New: `src/config/media.rs`, `src/server/media/` (`images.rs`, `slot.rs`,
  `sd_process.rs` and tests), `src/server/gpu_host.rs`, `src/server/routes/images.rs`.
- Changed: `config.example.toml` (`[media]`), `src/config/mod.rs`, `src/server/mod.rs`,
  the chat and admin routes, health output, `llama_output.rs` (output of `sd-server`).

## Hand test before the code (2026-12-10, RTX 4070 Ti Super, 1024x1024, `sd-cli`)
Peak memory includes about 2.2 GB used by the desktop.

| Run | Seconds | Peak GB |
|---|---|---|
| FLUX.2 klein 4B Q8, first run (files read from disk) | 146 | 10.7 |
| FLUX.2 klein, files cached | 5.6 (edit 10.8) | 10.7–11.8 |
| Ideogram 4.6 dev Q8 | 16 (edit 19) | 15.4 |
| Ideogram with `--offload-to-cpu` | 17 | 13.0 |

klein misspelt the test sign; Ideogram spelt it correctly. In the turnaround edit klein
drew front, side and back; Ideogram drew front and back only.

## Live test through Inferix (2026-12-11, `sd-server` master-1221-9e2415c, 1024x1024)
Qwen4 on both cards before and after; model files already in the system's file cache.

| Step | Result |
|---|---|
| klein, first image including the swap | 9.6 s, then 2.6 s each |
| Switch to Ideogram, first image | 17.7 s, then 11 s each; peak 13.5 GB |
| Chat during the quiet period | 503, `Retry-After: 10` |
| Chat after the quiet period | answered after 46 s, context 196,608 |
| Ctrl+C with an image model loaded | `sd-server` and Inferix both exit |
| Model path that does not exist | 500, llama-server started again |

The bad path found a fault: `sd-server` listens before it reads the model, so it started
and failed only on the first job, and the broken model kept the GPU. The first job on a
newly started model now gives the GPU back if it fails.

## Assumptions and risks
- Ready from `sd-server` does not mean the model is loaded, so `request_timeout_secs`
  has to cover reading it. `startup_timeout_secs` only covers the program starting.
- A first request that `sd-server` itself refuses costs a reload of the language model.
- A hard kill of Inferix leaves `sd-server` running, as it already does `llama-server`.
- Inferix cannot see other programs using the image card.
- A chat request that has passed the gate but not yet been counted could be cut off by a
  job starting in the same instant, as with a model switch.
- Ideogram 4.6 dev weights are under Ideogram's non-commercial licence, which allows
  commercial use only below USD 1M annual revenue.

## Part 2: `POST /v1/images/edits`
- A multipart form is translated to `sd-server`'s edit route, which uses each picture as a
  reference. That route reads no `strength`, so it is reported in `ignored`; `mask` is
  refused.
- Uploads are checked before the GPU changes hands (1 to 4 PNG, JPEG or WebP pictures of
  at most 64 megapixels), because `sd-server` skips a file it cannot decode and a failed
  first job costs a reload of the language model.
- Without `size`, the result follows the first picture, at most about a megapixel, in
  steps of 16 pixels.
- New: `src/server/media/edits.rs` and tests. The `imagesize` crate reads type and size
  from a file's header; `axum` and `reqwest` gained their `multipart` features.

### Live test (2026-12-11, through Inferix)
| Step | Result |
|---|---|
| Text file or GIF as the picture | 400; Qwen4 stayed loaded |
| klein, first edit including the swap | 13.7 s, then 4 to 6 s (PNG, WebP, JPEG) |
| 4032x3024 JPEG, no `size` | 1184x880 |
| Switch to Ideogram, edit | 25.5 s |
| Chat after the quiet period | answered after 106 s, the quiet period included |

It found that `sd-server` rounds a size up to a multiple of 16 (1000x700 gave 1008x704)
while the reply repeated the size asked for. The reply now reads the size from the
picture, for generations too. `base64` is now a direct dependency for that.

## Part 3: photographs stored sideways
- A picture with an orientation tag is turned upright and sent on as PNG, before the
  size is worked out. Others are passed on unchanged.
- The `image` crate (JPEG, PNG, WebP only) does the decoding.
- Live: a 768x1024 JPEG tagged to be turned came back 768x1024 and edited on its side
  before the fix, and 1024x768 upright after it.

## `strength`, tried but not built (2026-12-11, one picture, `sd-server` run directly)
- Starting from the picture alone redraws the scene at high strength: no good for edits.
- Using the picture as both reference and starting point (`init_image` with `strength`)
  keeps the layout, and strength sets how much of the edit shows. It is coarse and differs
  by model: klein changed partly at 0.6 and almost fully at 0.9; Ideogram showed little
  below 0.9.

## Part 4: `strength` and `rotate` on edits
- `strength` (0.1 to 1) makes the edit start from the first picture, cut and scaled to the
  result, with the pictures still used as references. Without it, edits are as before.
- `rotate` (0, 90, 180, 270, clockwise) turns the first picture, after its tag.
- Such requests go to `sd-server`'s `/sdapi/v1/img2img`, which takes pictures as fields.
  The first version put the starting picture in the settings block of the prompt; at
  2048x2048 `sd-server` failed with `regex_error(error_complexity)`.
- Live: `strength` 0.1, 0.6 and 1 on klein went from barely changed to the full edit;
  2048x2048 worked, noise included (25 s); two pictures with `n` 2 and a 20,000-character
  generation prompt worked; `rotate` turned clockwise. With `strength`, a `size` of
  another shape crops the first picture.

## Part 5: speech
- `POST /v1/audio/speech` runs `sherpa-onnx-offline-tts` once per request, on the CPU. It
  does not touch the GPU, so no model is unloaded. One request is spoken at a time.
- Config: `[media.speech]`. New: `speech.rs`, `speech_text.rs`, `speech_process.rs`,
  `routes/speech.rs`; dependency `unicode-normalization`; `speech_args.rs` (the code page) uses `GetACP`, the one `unsafe` call.
- Each request writes its WAV to `inferix-speech` in the temporary folder; Inferix removes
  that file once read.

### Choice of program
- `sherpa-onnx` 2.0.4 dropped eSpeak and silently skipped numbers, times, dates, prices,
  unknown names and, in one test sentence, "arrived". 1.13.8 spoke them all.
- On Windows 1.13.8 reads its arguments in the system code page: curly quotes, dashes and
  accented letters arrived garbled and added about 3 s of noise to a short sentence.
  Inferix therefore reduces the text to plain ASCII English first.
- British voices need the language `en`; `en-gb` fails.
- The text is passed after `--`, so that it cannot be read as an option.

### Live (a second copy on spare ports, CPU only)
- American and British voices, speed 0.5 and 2, numbers, names, curly quotes, text that
  looks like an option, three requests at once, and the refusals behaved as described.
- 4080 characters made 215 s of audio (10.3 MB) in 70 s.
- A 3.6 s sentence took from 1.7 s to 8 s. Through the test copy: 1.8 s to 8 s. By hand it
  held at about 7 s while the test copy was up, and at 1.7 to 1.9 s afterwards, with or
  without a bare CPU-only `llama-server` beside it. The extra time was spent before the
  model had loaded. The cause is not known: to be measured again on the real server.

### Other languages
- The 49 voices of Kokoro v1.0 apart from Japanese: American and British English, Spanish,
  French, Hindi, Italian, Brazilian Portuguese and Mandarin. Each voice's first letter
  gives its eSpeak language and lexicon; Mandarin uses its lexicon (plus the English one
  for foreign words) and no language code.
- Japanese is left out: its kanji came out as "Skip OOV" warnings and 1.6 s of audio.
- Non-English text keeps its letters. For the program to read them, under Windows-1252 each
  UTF-8 byte is sent as the character that code page maps to that byte, which the
  conversion turns back into the byte (checked: the program received the same bytes for
  Spanish, French, Hindi, Italian, Portuguese, Mandarin and Japanese text). `GetACP` tells
  which code page is in use; on any other, non-ASCII text is refused for these voices.
  Elsewhere the text is passed as it is.
- Sound of the new languages was not judged by ear.

### Assumptions and risks
- The model is read again for every request, which is most of the time a short one takes.
- A client that gives up mid-request may leave that request's WAV in the temporary folder:
  Windows can refuse to remove a file until the stopped program has gone.

## Not media: Qwen4 drafting test (2026-12-11)
- Unsloth's updated MTP layer (7 December) tried on Qwen4, both cards, 192K: no gain, so
  drafting stays off. Figures are in the README, "Speculative Decoding".
- README brought up to date for phases 10 to 38 (status, features, `[media]` settings,
  endpoints, failed-switch behaviour, current default).

## Part 6: cloned voices (ZipVoice, Pocket TTS)
- `model` on `/v1/audio/speech` now takes `kokoro-82m`, `zipvoice` or `pocket-tts`. The two
  new ones speak in the voice of a clip in `voices_dir` (`name.wav`, and `name.txt` with the
  words for ZipVoice). Both run through the same `sherpa-onnx` program on the CPU.
- Without `model`: a Kokoro voice name goes to Kokoro, a clip name to `clone_model`.
- New: `speech_numbers.rs` (digits, times, money, ordinals and dates written as words, used
  for ZipVoice, which dropped the "3" of "3:45"), `speech_voices.rs` (the clip folder; names
  limited to letters, digits, `-` and `_`), `speech_command.rs` (arguments per model),
  `kokoro_voices.rs` (the voice table moved out of `speech.rs`).
- `speed` is refused for both clone models: Pocket TTS ignored it, and ZipVoice crashed
  (exit code 0xC0000374) at 1.5 and gave 8.8 s for a line of 4.4 s at 0.7.
- Reference text goes through the same ASCII reduction as the input.
- Models: ZipVoice `distill-int8-zh-en-emilia` (109 MB) and Pocket TTS `int8-2026-01-26`
  (98 MB), checked against the published digests; vocoder `vocos_24khz.onnx`.
- Live (CPU-only copy, five clips from the LibriVox Character Voices set): ZipVoice took 8 to
  42 s for lines of 8 to 10 s of speech, Pocket TTS 2.6 to 16 s for 6.5 to 7.5 s.
  Refusals (unknown clip, `../` in a name, `speed`, unknown model) answered as designed.
  Likeness was not judged by the author; the user listens.

### Follow-up: what the clones really say (checked with Whisper base.en)
- After the user heard odd audio, results were transcribed with Whisper base.en through
  `sherpa-onnx-offline` (208 MB, from the `asr-models` release; no published digest to check).
- Pocket TTS garbled "$5.50" ("it costs 5 din") and changed the first words of short lines
  ("Meet me" to "We need to"). Numbers are now spelled out for Pocket TTS as well. First-word
  damage remains and differs from run to run.
- ZipVoice with the 12 s old-woman clip repeated the line exactly; with the 25 s VCTK clip it
  produced "rainbows". Clips of 5 to 15 s with an exact transcript work best.

## Part 7: sound effects (`/v1/audio/sfx`)
- New: `scripts/sfx/sfx_worker.py` (standard-library HTTP server around the Stable Audio Open
  `diffusers` pipeline; loads the model before listening) and `test_sfx_worker.py` (10 tests,
  no GPU needed); `src/server/media/sfx.rs` (request checks), `sfx_process.rs`,
  `child_server.rs` (start, wait and stop a child HTTP server, moved out of `sd_process.rs`),
  `media_process.rs` (`MediaProcess::{Image, Sound}`, what the GPU slot now holds),
  `src/server/routes/sfx.rs`, `src/config/media_tests.rs`, `sfx_tests.rs`.
- Changed: `GpuSlot` now holds a `MediaProcess`; `MediaModel` has a `kind`; `MediaConfig` has
  `sfx` (`SfxConfig`); the swap logic itself is unchanged. Messages say "media model".
- Limits: prompt 500 characters; 0.5 to 47 s; 5 to 200 steps; WAV only.
- Hand test before building: footsteps, door, laser, rain, 16 to 30 s each at 100 steps, 5.5 GB.
  The user judged them "pretty good". The user thinks the times came from a busy machine.
- Risks: the worker needs its own Python environment; the NVIDIA card is shared with the
  desktop; the model licence has a revenue limit. Live swap test passed: first clip 21 s including the swap, second 9 s, chat back after the quiet period.

## Part 8: `GET /v1/media/models`
- New: `src/server/media/catalog.rs` (the answer, and `nvidia-smi` memory reading with a
  5 s limit), `catalog_tests.rs` (10 tests), `src/server/routes/media_models.rs`.
- GPU memory comes from `nvidia-smi` because the default build has no NVML (it is behind the
  `cuda` feature); the first card's numbers are reported. Without `nvidia-smi` the device is
  `cpu` and memory is `null`.
- Added `voices` to `tts` entries (an extension of the shared spec).

## Part 9: MOSS-SoundEffect v2.0 as a second sound model
- New: `scripts/sfx/sfx_stable.py`, `scripts/sfx/sfx_moss.py` (the engines), `MossConfig` and
  `MOSS_MODEL` in `src/config/media.rs`, `[media.sfx.moss]`.
- Changed: `scripts/sfx/sfx_worker.py` now has no model code: `--engine stable|moss`, a
  `SoundMaker` that makes a silent clip again (next seed, wider latent, 3 tries) and returns the
  seed in `X-Seed`. Rust: `SfxConfig::models/limits/model(name)`, `sfx.rs` picks the model and
  uses its limits, `SfxProcess::start(sfx, model)` runs the engine's Python, `generate` returns
  a `Clip` with the worker's seed, `/v1/media/models` lists both.
- Findings behind it: v1 8B (autoregressive) took 92 to 233 s a clip with part of the model in
  system memory; v2.0 (1.3B flow-matching) took 165 to 212 s with the default 30 s latent and
  2.5 to 9 s with a latent of clip plus margin. Some prompt, length, seed and latent
  combinations (a 4 s door in a 6 s latent, seeds 2 and 42) give exact silence every time;
  an 8 s latent with seed 42 did not, but seed 2 was silent in an 8 s latent too. The clips are not
  exact zeros: their peak is 5 or 6 steps of 16-bit audio (about 0.00015), which a first guard
  threshold of 0.0001 missed; it is now 0.001. Cause unknown; the worker retries.
- Risks: the MOSS worker holds 13 to 14.5 GB of the card; its Python environment pins older
  `transformers` and `diffusers`; the pipeline code comes from a local clone, which was read
  (no network, process or `eval` calls in the inference path).

## Part 10: no metadata in generated pictures
- Found: `sd-server` writes the prompt and a settings script (with the path of every model file)
  into the PNG text chunks; a video clip made with `sd-cli` held the prompt, seed and model
  paths too. Inferix returned the PNG as it came.
- Changed: `sd_process.rs` builds the command in `sd_server_command` and always passes
  `--disable-image-metadata` (the flag covers images and videos). New
  `src/server/media/png_clean.rs`: `strip_png_metadata` drops `tEXt`, `zTXt`, `iTXt` and `eXIf`
  chunks and copies the rest unchanged; `images::reply` runs every picture through
  `clean_base64`, for generations and edits alike. A picture that is not a whole PNG is
  returned as it was.
- Tests: `png_clean_tests.rs` (7), `sd_process_tests.rs` (3), one in `images_tests.rs`.
- Video: Inferix has no video endpoint yet; a future one must keep the flag and clean the clip.
- Risks: an older `sd-server` without the flag will not start (the flag is in the b1221 build in
  use); a picture already saved in `sd-server`'s output folder before this change keeps its
  metadata.

## Part 11 — Video, step 1: model settings and request checks

Video is built in steps; this one adds settings and validation only. No endpoint yet, so
nothing new runs on the GPU.

### Changed
- `config/media.rs`: `MediaKind::Video`; `VideoLimits` (`max_frames` 97, `max_pixels`
  960×544, `default_width/height`, `default_frames` 97, `fps` 24, `steps` 8) as the optional
  `[media.models.video]` table; `MediaConfig::image_models()`, `video_models()`,
  `find_video()`. `find()` and `is_configured()` now look at image models only, so a video
  model in `[[media.models]]` is never picked for a picture.
- `server/media/video.rs` (new): `prepare()` checks a request: model, prompt (not empty, at
  most 8 KiB), size (multiples of 32, within `max_pixels`), frames (8k+1, 9 to `max_frames`),
  optional base64 starting picture, seed.
- `server/media/catalog.rs`: `GET /v1/media/models` lists video models with their limits
  (no paths or arguments).
- `server/media/media_process.rs`: a video model starts `sd-server`, as an image model does.

### Tests
`video_tests.rs` (9), two in `config/media_tests.rs`, one in `catalog_tests.rs`.

### Assumptions and risks
- The limits are those measured with LTX-2.5 Q3 on a 16 GB card (about 15.2 GB peak). A
  larger quantisation may need lower limits; measure before raising them.
- The model's `args` must include `--backend cuda0`: with the Vulkan build present,
  `sd-server` picks the slower Intel card by itself.
- `video.rs` and `find_video()` carry `allow(dead_code)` until the endpoint uses them.

## Part 12 — Video, step 2: talking to sd-server

Still no endpoint; these are the pieces the endpoint will call.

### Changed
- `server/media/video_wire.rs` (new): `submit_body()` builds the `vid_gen` body from a checked
  job (distilled-model settings: Euler, guidance 1, WebM); `report()` reads a job from
  `sd-server`'s answer and copies out only the state, a stage/count progress and the clip
  (base64, fps, frames). `generation_info` (prompt, settings, model file paths), `error` text
  and any other field are never copied. `job_id()` accepts only letters, digits, `-` and `_`,
  so an id cannot change the URL it is put in.
- `server/media/sd_process.rs`: `submit_video()`, `video_job()` and `cancel_video()` call
  `POST /sdcpp/v1/vid_gen`, `GET /sdcpp/v1/jobs/{id}` and `POST /sdcpp/v1/jobs/{id}/cancel`.

### Tests
`video_wire_tests.rs` (7): body fields, starting picture, ids, no `generation_info` in a
report, progress fields, state names, a bad clip.

### Assumptions and risks
- The three HTTP methods are not tested against a fake server: `SdProcess` needs a real child
  process. They are exercised by the live test in the last step.
- With `--disable-image-metadata` the WebM carries no prompt or paths (checked on real clips);
  the clip is passed on as `sd-server` wrote it.
- A failed job reports only that it failed; the reason stays in the log, because `sd-server`'s
  error text can hold paths.
- Allowances for dead code stay until the endpoint uses these.

## Part 13 — Video, step 3: the endpoint, job store and runner

Video can now be asked for. The GPU part of step 4 of the plan came with it, because a video
job runs inside the same GPU slot as an image job.

### API
| Method | Path | Does |
|---|---|---|
| POST | `/v1/video/generations` | Checks the request, starts a job, answers 202 with the job. 404 if no video model is set up, 400 for a bad request, 429 when four jobs are waiting or running. |
| GET | `/v1/video/jobs/{id}` | Status (`queued`, `running`, `completed`, `failed`, `cancelled`), progress (stage and counts), `content_url` when done. |
| GET | `/v1/video/jobs/{id}/content` | The WebM. 409 until completed; 410 if it was removed to make room. |
| POST | `/v1/video/jobs/{id}/cancel` | Stops a waiting or running job. |

### Added
- `server/media/video_jobs.rs`: the in-memory job store. Finished jobs are forgotten after
  1 hour; only the newest 3 clips are kept (each is tens of MB); 4 jobs may wait or run.
- `server/media/video_run.rs`: `drive()` submits to `sd-server`, polls every 2 s, passes a
  cancel on, gives up after `request_timeout_secs`, and decodes the clip. It talks to
  `sd-server` through the `VideoApi` trait, so the tests use a fake one.
- `server/routes/video.rs`: the four routes. The job runs on its own task inside
  `gpu.run`, so llama-server stops for it and chat gets 503 until the quiet period after it,
  as with images.
- `AppState.video_jobs`; `routes/images.rs` shares `error()` and `random_seed()`.
- The `allow(dead_code)` markers of steps 1 and 2 are gone.

### Tests
`video_jobs_tests.rs` (6), `video_run_tests.rs` (7, with a fake `sd-server`), 3 on the
job description in `routes/video.rs`.

### Assumptions and risks
- A job that is cancelled while it waits for the GPU still makes the slot load the model
  before it is dropped; it never reaches `sd-server`.
- A failed job tells the client only "see the server log"; the reason is logged.
- Jobs are lost on a restart. Chat is held for the whole job, up to `request_timeout_secs`
  (900 by default; a clip took about 2 minutes plus model loading).
- Not yet run against a real `sd-server`; that is the live test of the last step.

## Part 14 — Video, step 5: documentation

- `README.md`: a Video section (the three calls, request fields, job behaviour, the GPU swap and
  chat 503, memory figures from the spike, `--backend cuda0`, the LTX-2.x licence terms and
  the four model files), a Features row, the endpoint table, the `[[media.models]]`
  description (`kind`) and the `type` list of `/v1/media/models`.
- `config.example.toml`: a commented LTX-2.5 model with its limits.
- No code changed. Figures are from one machine (16 GB NVIDIA card, 4-second clip); the Q4
  model is measured in the live test, and the limits may change with it.

## Part 15 — Video, step 6: live test

Run through the real endpoint with the release build, on one 16 GB NVIDIA card (CUDA only),
model `UD-Q4_K_XL`, 960x544, 97 frames, a starting picture.

- First job 361 s (about 250 s of model loading, then 8 steps at about 10 s, then encoding);
  video memory peaked at 15,614 of 16,376 MiB; `sd-server` used about 31 GB of system RAM.
- Chat during a job: 503 with `Retry-After: 10`. Cancel of a running job: stopped in 26 s,
  state `cancelled`.
- No reply held a path, a model file name, the prompt or `generation_info`. The WebM held no
  prompt or path; its only readable text is the writer name.
- Not covered: the picture quality was not examined here (no `ffmpeg` on the machine); an
  earlier spike with Q3 showed no flicker.
- Risk: the Q4 margin on a 16 GB card is about 0.75 GB. Another program using video memory
  (a game, a browser with hardware acceleration) can make a job fail.

## Part 16 — Video as Ogg Theora (`.ogv`) for Godot

Godot 4 plays only Ogg Theora; `sd-server` writes WebM, WebP or AVI. Inferix now converts.

### Changed
- `config/media.rs`: `[media] ffmpeg_path` (unset turns `ogv` off) and `theora_quality`
  (default 7, held to 0 to 10).
- `server/media/video.rs`: `VideoFormat` (`webm`, `ogv`); a request may set `output_format`.
  `ogv` without `ffmpeg_path` is a 400 that names no path; other values are a 400.
- `server/media/video_convert.rs` (new): `Ffmpeg` runs `ffmpeg` with the WebM on stdin and the
  Ogg on stdout (no files), `-an`, `-map_metadata -1`, bit-exact flags; 300 s limit; the
  output must start with `OggS`. `in_format()` converts or passes the WebM on. A `Converter`
  trait lets tests use a fake.
- `routes/video.rs`: the conversion runs after the GPU is given back, with progress stage
  `converting`; a failure fails the job with the usual "see the server log". The job reply
  has `format`; `/content` answers `video/ogg` or `video/webm` with a file name.
- `/v1/media/models` lists `output_formats` for a video model.
- README (a section for Godot and the `[media]` rows) and `config.example.toml`.

### Measured (the live clip, 960x544, 97 frames, 22 MB WebM; ffmpeg 9.1 from gyan.dev)
| `theora_quality` | size | SSIM vs the WebM |
|---|---|---|
| 5 | 1.2 MB | 0.943 |
| 7 | 2.4 MB | 0.969 |
| 9 | 4.8 MB | 0.983 |

Conversion takes 2.9 s. Piping gave a byte-identical file to converting from a file.

### Tests
`video_convert_tests.rs` (8, plus one opt-in test that runs the real ffmpeg:
`cargo test real_ffmpeg -- --ignored` with `INFERIX_TEST_FFMPEG` and `INFERIX_TEST_WEBM`),
one in `config/media_tests.rs`.

### Assumptions and risks
- The only readable text left in the Ogg file is the encoder name `Lavc libtheora`; no prompt,
  path or `ffmpeg` version tag.
- Theora decodes on the CPU in Godot; test 960x544 playback in the project.
- Not checked: playback inside Godot itself.

## Part 17: MiniMax H3, a video model with sound

### Behavior
- A second `kind = "video"` model can be MiniMax H3, which returns stereo audio with the clip.
- Each video model has its own frame rule (`frame_step`, `frame_offset`, `min_frames`). The
  defaults are LTX's 8k+1 from 9, so existing settings behave as before. `image_input = false`
  refuses starting pictures.
- The folder of `ffmpeg_path` is put first on `sd-server`'s `PATH` (that process only):
  `sd-server` needs `ffmpeg` to save a WebM with sound.
- `.ogv` output keeps sound as Vorbis. A silent clip stays silent.
- Settings are checked when the config is read: a video model's `default_frames` must fit its
  own rule and `max_frames`, and a model with `--audio-vae` needs `ffmpeg_path`.

### Files
- `src/config/{media.rs, mod.rs}`, `src/server/media/{video.rs, video_convert.rs,
  sd_process.rs, catalog.rs}` and their tests; README; `config.example.toml`.

### Assumptions and risks
- `sd-cli` writes the prompt and model paths into a WebM with sound; `sd-server` with
  `--disable-image-metadata` does not (checked). That flag stays mandatory.
- Peak video memory is about 15.7 GB of 16 GB at 864x480 and 124 frames, so the limits for
  H3 should not be raised without measuring.

### Live test (through the API, 16 GB card, model files on a SATA SSD)
| request | result | time |
|---|---|---|
| H3, prompt, 864x480, 124 frames, `webm` | VP9 + stereo Opus | 330 s |
| H3, prompt, 640x352, 56 frames, `ogv` | Theora + stereo Vorbis | 55 s |
| H3, starting picture, 640x352, 56 frames, `webm` | follows the picture; VP9 + stereo Opus | 65 s |
| LTX-2.5 (default model), 640x352, 25 frames, `webm` | unchanged: silent VP8, first load from a hard drive | 435 s |

No clip or job reply contained the prompt or a model path.

## Part 18: Transparent pictures

### Behavior
- `POST /v1/images/background-removal` returns a picture's subject as a transparent PNG.
- `background` (`auto`, `transparent`, `opaque`) on image generation and editing. `auto` keeps
  an edit transparent when the first picture was. `transparent` is refused with a 400, before
  any GPU work, when background removal is not set up.
- Pictures with transparency are flattened onto grey before `sd-server` sees them.
- Off until `[media.background]` names a Python and a model.

### Files
- New: `src/config/background.rs`, `src/server/media/{cutout.rs, cutout_process.rs,
  cutout_tests.rs}`, `src/server/routes/background.rs`, `scripts/media/cutout.py`.
- Changed: `media/{images.rs, edits.rs}`, `routes/{images.rs, mod.rs}`, `server/mod.rs`,
  `config/{media.rs, mod.rs}`, README, `config.example.toml`.

### Choice of model
BiRefNet-lite (MIT) and ISNet general-use (Apache-2.0) were tried on four generated sprites,
on the CPU. ISNet took 0.5 s but made a glass bottle see-through and kept part of a shadow;
BiRefNet-lite took about 5 s and handled hair and the gaps in a tree canopy.

### Assumptions and risks
- A drawn drop shadow can be kept as part of the subject.
- One picture at a time; a run takes a few gigabytes of system memory.

### Live test
| request | result | time |
|---|---|---|
| `background-removal`, a 768x768 sprite | transparent PNG; the language model stayed loaded | 7 s |
| generation with `background: transparent` | transparent PNG | 14 s |
| edit of the transparent sprite ("polished gold armor") | edited, and still transparent | 12 s |
| generation without `background` | opaque, as before | 1 s |

## Part 19: Masks on image edits

### Behavior
- `/v1/images/edits` accepts `mask` (OpenAI convention: transparent where the edit happens).
- The edit goes to `sd-server`'s `img2img` route with the mask, and with the picture also as
  a reference image: tried by hand first, the model did poorly without the reference.
- `sd-server` changes pixels outside its mask, so the answer is pasted into the original:
  outside the mask the reply is identical to the upload, alpha included.
- `size` is refused with a mask; the result has the picture's size.

### Files
- New: `src/server/media/{masks.rs, masks_tests.rs}`.
- Changed: `media/{edits.rs, images.rs, mod.rs}`, `routes/images.rs`, README.

### Assumptions and risks
- In a large picture with a small mask, the model works on the whole picture scaled to about
  a megapixel, so the changed area can be softer than its surroundings.

### Live test (768x768 pictures)
| request | result | time |
|---|---|---|
| a crown on a transparent knight sprite | crown added, still transparent; 0 of 533,455 pixels changed outside the mask | 20 s |
| red potion to green | liquid changed; 0 of 510,065 pixels changed outside the mask | 3 s |

## Part 20: Steps per video request, and a fast H3

### Behavior
- `/v1/video/generations` takes `steps`. Without it the model's configured number is used, as
  before. A model allows 1 to `max_steps` (default 50).
- A video model can list `sigmas`: a noise schedule for each number of steps it supports. A
  request may then ask only for those numbers, and the schedule is sent to `sd-server` as
  `custom_sigmas`. This is what a distilled model such as HyperFlow H3 Flash needs.
- Schedules are checked when the config is read. `/v1/media/models` reports each video
  model's steps.

### Files
- `config/media.rs`, `server/media/{video.rs, video_wire.rs, catalog.rs}` and their tests;
  README.

### Live test
| request | result | time |
|---|---|---|
| fast H3, no `steps` (8), 5 s at 864x480 | matches the `sd-cli` preset clip, SSIM 0.991 | 132 s, first job |
| fast H3, `steps: 6` | matches the `sd-cli` preset clip, SSIM 0.992 | 84 s |
| fast H3, `steps: 5` | refused: "`steps` must be 4, 6 or 8 for this model" | |
| H3, `steps: 10`, 2.3 s at 640x352 | completed | 56 s |

The schedules must be the shifted ones. With the unshifted grids from the model card a job
still completes, but its clip is a different and worse one (SSIM 0.79 against the preset).

## Part 21: holes in cut-outs

Background removal cut light and dark details out of subjects: the white spots of a mushroom,
both eyes of a ghost. `cutout_holes.rs` closes an enclosed hole when its colour is not the
background's. Measured on generated props: real gaps (ring, mug handle, ladder) are within 7
levels of the background colour, punched holes 44 or more away; the threshold is 25.

- Done in Rust on the script's answer, so it works with any configured script.
- What was transparent in the uploaded picture already is never filled.
- Risk: a real gap through which something of another colour shows is closed.

## Part 22: tileable textures

`"tileable": true` on a generation. `tileable.rs` evens out the lighting, then three times
moves a seam to the middle, covers it with the best-fitting texture from elsewhere in the
picture and inpaints it. sd.cpp's `--circular` does not make this model's pictures tile, and
inpainting a bare or blurred seam makes the model copy the seam or the blur, because it is
also shown the picture as a reference.

Live: grass, lava and a brick wall at 512 in 6-13 s, sand at 1024 in 21 s, all without a
visible seam when repeated 2x2.

## Part 23: upscaling

`POST /v1/images/upscale`: Real-ESRGAN through `sd-cli`, at 2x or 4x. The model drops
transparency, so alpha is split off, resized on its own and put back, and visible colour is
spread into the invisible pixels first so that edges do not darken. The CPU is the default
because it leaves the chat model loaded; `device=gpu` holds the GPU like an image job.

Live, a 512 pixel cut-out: 2x on the CPU in 25 s with chat still Ready, 4x on the GPU in 5 s,
transparency intact in both.

## Part 24: style LoRAs

`lora` on generations and edits, by a name from `[[media.lora.styles]]`, bound to the models
the LoRA was trained for.

- `sd-server`'s OpenAI routes refuse a LoRA, so a request with one goes through its `sdapi`
  routes. It does not read `<lora:...>` from prompt text.
- LoRAs published with diffusers' layer names are applied about a third by sd.cpp, with no
  error. `scripts/media/convert_lora.py` renames them, and a file in another naming is refused.
- Strength is capped at 2: the pixel-art LoRA tried is right at 1, distorted at 2, noise at 4.

Live: comic and pixel-art on generations, comic on a plain edit, a strength edit and a
tileable texture; the request after a LoRA one is unaffected.

## Part 25: 3D models from a picture

`POST /v1/3d/generations`: TripoSR (MIT) through `scripts/media/image_to_3d.py`, run once per
model while holding the GPU as an image job does. The script runs offline with a minimal
environment, shims out TripoSR's compiled dependencies, drops loose fragments, simplifies to
the triangle count, bakes a texture and writes a Y-up `.glb` standing on the ground.

Settings compared on a chest, a barrel and a mushroom: a baked 1024 texture is much sharper
than vertex colours for about 2 s more; resolution 384 costs 3 s for almost no gain; threshold
12 against 25 makes little difference.

Live through the API: 14-20 s each including the GPU handover, 15k triangles, 1.1-1.3 MB.
Not yet opened in Godot itself.

## Part 26: TRELLIS.2, and 3D as jobs

TRELLIS.2 (through trellis.cpp) is the default 3D model; TripoSR stays as `"model": "triposr"`.
A request takes a picture or a `prompt`; a prompt is drawn by the image model and cut out first.

Files created: `src/server/media/jobs.rs`, `src/server/media/glb.rs` (+ tests),
`docs/images/*.jpg`.
Files modified: `src/config/mesh.rs`, `src/server/media/{mesh,mesh_process,video_jobs,catalog}.rs`,
`src/server/routes/{mesh,video,images}.rs`, `src/server/mod.rs`, `README.md`.
Refactor: moved the job store from `video_jobs.rs` to `jobs.rs`, generic over what a job remembers.

Behavior changes:
- `/v1/3d/generations` answers 202 with a job instead of the model itself, for both models.
  New: `GET /v1/3d/jobs/:id`, `GET .../content`, `POST .../cancel`.
- `resolution` and `threshold` are accepted for TripoSR only.

Measured on a 16 GB card, resolution 512, 15k triangles: about 3 minutes a model, 6-7 GB VRAM,
2-4 MB files. At resolution 1024 the refining stage alone was on course for 50 minutes.

Assumptions and risks:
- Needs trellis.cpp 0.9.1 for `--faces`; at the time of writing that is a commit on its main
  branch with no release binaries, so it was built from source.
- A `.glb` from trellis-cli is scaled and placed by adding a root node. This expects a Y-up
  model without node transforms, which is what that version writes.
- Facing was checked on a chest and an armchair; it is not enforced.

## Part 27: picture similarity

`POST /v1/images/similarity` scores up to 32 pictures against a reference with DINOv3 ViT-S/16
(ONNX), run on the CPU by a small Python script, once per request.

Files created: `src/config/similarity.rs`, `src/server/media/{similarity,similarity_process}.rs`
(+ tests), `src/server/routes/similarity.rs`, `scripts/media/similarity.py`,
`docs/images/similarity.jpg`.
Files modified: `src/config/{mod,media}.rs`, `src/server/media/{mod,edits,catalog}.rs`,
`src/server/{mod.rs,routes/mod.rs}`, `README.md`.
Refactor: the check of one uploaded picture is its own function in `edits.rs`, so that a route
with its own picture count can use it.

Measured through the API: 0.99 for a sprite against its cut-out, 0.84-0.88 against masked edits
of it, 0.11 against an unrelated prop; 7 candidates in 0.9 s including starting Python. ViT-B
was tried too: twice as slow and no better at telling these apart.

Assumptions and risks:
- Scores are returned raw. No threshold is built in.
- One view of a 3D model is not enough to judge it (0.58 front, 0.78 three-quarter), so an
  automatic check of 3D results will need several renders.

## Part 28: checking 3D models against their picture

A finished model is rendered from 36 angles on the CPU and scored against its picture with the
DINOv3 model of Part 27. A TRELLIS.2 model under the mark is made again with another seed, and
the best attempt is kept.

Files created: `src/server/media/{mesh_check,mesh_check_process}.rs` (+ tests),
`scripts/media/check_3d.py`, `docs/images/3d-check.jpg`.
Files modified: `src/config/mesh.rs`, `src/server/media/{mod,mesh,mesh_tests,jobs}.rs`,
`src/server/routes/mesh.rs`, `README.md`.

Behavior changes:
- New request field `attempts` (1-3). New fields on a completed 3D job: `match`, `attempts`,
  `model_seed`.
- With `[media.similarity]` set up, a TRELLIS.2 request without a seed may take a second
  model's time.

Measured before choosing the mark, six props: good TRELLIS.2 models scored 0.79-0.90, the one
failure (an object inside a slab) 0.68, the same picture with other seeds 0.77 and 0.81, and
a picture against another prop's model at most 0.50.

Assumptions and risks:
- The mark of 0.72 rests on one real failure. It is a setting.
- The renderer reads what the two generators write: indexed triangles with a base colour
  texture. TripoSR without a texture is not checked.
- The score is taken from the best view, so a good front hides a bad back.

## Part 29: music generation

`POST /v1/audio/music`, as jobs like 3D and video, with four models: ACE-Step 1.5 XL (default)
and standard through acestep.cpp, Stable Audio Open through the existing sound effects worker,
and MusicGen through a Python script.

Files created: `src/config/music.rs`, `src/server/media/{music,music_process,child_run}.rs`
(+ tests), `src/server/routes/music.rs`, `scripts/media/musicgen.py`.
Files modified: `src/config/{mod,media}.rs`,
`src/server/media/{mod,media_process,mesh_process,catalog,video_convert}.rs` (+ tests),
`src/server/{mod.rs,routes/mod.rs}`, `README.md`.

Refactor: moved the generator process runner (`KEPT`, `finished`) from `mesh_process.rs` ->
`child_run.rs`, shared by 3D and music.

Behavior changes:
- New routes under `/v1/audio/music`; `/v1/media/models` lists models of type `music` with their
  license and whether their output may be sold.
- A music job that runs a program holds the GPU under a name of its own (`MediaKind::Music`), so
  any loaded image or sound model is unloaded first. Reusing the image holder, as 3D does,
  would leave image weights beside the music model.
- A failed Ogg encode is tried once more.

Measured on an RTX 4070 Ti Super, XL: 30 s of music in 11 s, 3 min in 24 s, 10 min in 61 s;
peak GPU memory 8.2 GB, directly after an image job.

Assumptions and risks:
- ACE-Step is not reproducible from its seed: the same request twice gave different files.
- ffmpeg crashed once ("stack smashing detected") encoding a 10-minute track and could not be
  made to do it again. The retry is aimed at that; the cause is unknown.
- Stable Audio's worker cannot be interrupted, so cancelling it discards the clip afterwards.
- Finished tracks are kept in memory like other job results; 10 minutes of WAV is 115 MB.
- `"loop": true` returns a seamless loop (`music_loop.rs`): 20 s more is generated, the loop is cut
  from 8 s in, and the 4 s after the cut are blended into its start at equal power. ACE-Step up to
  580 s, Stable Audio Open up to 27 s, not MusicGen, not with lyrics. Judged by ear on one
  30-second ambient track before it was built.

## Fix: flaky port tests

Tests that close a port and then expect it to be free failed at random. On Windows a socket made
by `tokio` is inheritable, so a program started by another test while such a socket was open kept
its port taken. Reproduced 40 of 40 times; a `std` socket, 0 of 40.

A second, smaller cause: the kill test waits for its helper program to take a port by trying to
bind that port, so the helper's own bind could fail. The helper now retries. With both fixed the
suite passed 60 of 60 parallel runs.

Files modified: `src/server/llama_process.rs`, `src/server/media/child_server_tests.rs`,
`src/server/{access_guard_tests,request_limit_tests}.rs`.

Behavior changes: `check_port_available` probes with a `std` socket. Before, a media program
started during the check could make the next llama-server or sd-server start fail with
"port is already in use".

## Fix: child processes held the server port

The API listener was bound with `tokio`, so on Windows every program Inferix started inherited
it. If Inferix died and left one running, port 7432 stayed taken and Inferix could not start
again. The listener is now bound with `std` and handed to `tokio`.

Files created: `src/server/listener.rs` (with tests). Files modified: `src/server/mod.rs`.

## Music from a clip

`POST /v1/audio/music` takes a multipart form with one or two audio files and a `mode`: `extend`,
`replace`, `restyle`, `match` or `merge`. All five are ACE-Step tasks (repaint, cover, reference
audio); no new models or programs.

Files created: `src/server/media/{music_clip,music_clip_tests,music_upload}.rs`,
`src/server/routes/music_upload.rs`. Files modified: `media/{music,music_process,music_tests,
video_convert,catalog,mod}.rs`, `routes/{music,mod}.rs`, `README.md`.

Behavior changes: music jobs report `mode` (null without clips) and `/v1/media/models` lists
`modes`. JSON requests are unchanged.

Verified live: every mode on XL with ogg uploads; extend and restyle on the standard model; wav,
mp3 and flac uploads; refusals for a playlist, a broken file and an unsupported model.

Assumptions and risks:
- Uploads are identified by their first bytes and decoded with the format forced and ffmpeg
  limited to the pipe, so a playlist cannot make it open other files.
- ACE-Step sometimes writes a near-silent second into a transition. There is no automatic retry.
- Decoded clips are held in memory while their job waits (about 115 MB for 10 minutes).

## Temp folder cleanup

A job that is running when Inferix is killed leaves its working folder behind. Inferix now looks
for such folders at startup and every hour, and removes those older than 6 hours that are named
exactly like a job's folder (`inferix-<kind>-<uuid>`). Also stopped two tests from leaving files
in the temp folder: a voices folder per cloning test, and `inferix-test.ogv`.

Files created: `src/server/media/temp_sweep.rs`. Files modified: `src/server/mod.rs`,
`src/server/media/{mod,speech_tests,video_convert_tests}.rs`.

## Stems and added instruments

- `POST /v1/audio/stems` splits a track into vocals, drums, bass and other with Demucs (htdemucs),
  on the CPU, as a job with one download URL per stem.
- `mode: add` on `POST /v1/audio/music` writes a part for one instrument and returns it alone
  (ACE-Step's lego task, on the XL base model).

Files created: `scripts/media/stems.py`, `src/server/media/stems_process.rs`,
`src/server/routes/stems.rs`. Files modified: `src/config/{mod,music}.rs`, `src/server/mod.rs`,
`src/server/media/{catalog,jobs,mod,music,music_clip,music_clip_tests,music_process,music_tests,
temp_sweep}.rs`, `src/server/routes/mod.rs`, `README.md`.

Behavior changes: `Jobs` is generic over its result and can hold fewer finished results. New
config section `[media.music.stems]` and key `media.music.ace.base`.

Assumptions and risks:
- The base model returns its input unchanged at guidance 1.0; requests use guidance 4.
- Only drums, bass and strings have been run as added instruments.
- Demucs runs with `HF_HUB_OFFLINE` and without the implicit Hugging Face token.

## Note-by-note editing

- `POST /v1/audio/midi` returns the notes of a track (Basic Pitch), as JSON or a MIDI file.
- `POST /v1/audio/notes` renders edited notes with a SoundFont and splices them into the recording
  for the seconds named, leaving the rest of it untouched.

Files created: `scripts/media/notes.py`, `src/server/media/{notes_patch,notes_patch_tests,
notes_process}.rs`, `src/server/routes/notes.rs`. Files modified: `src/config/{mod,music}.rs`,
`src/server/mod.rs`, `src/server/media/{catalog,mod,music_loop,temp_sweep}.rs`,
`src/server/routes/mod.rs`, `README.md`. New config section `[media.music.notes]`.

Verified live on a piano stem and a bass stem, including a sample-by-sample comparison outside
the edited seconds.

Assumptions and risks:
- Restyling the edited track instead of splicing was tried and rejected: it kept 19% of the new notes.
- Everything in the uploaded file is replaced during the edited seconds, so it should hold one instrument.
- librosa's numba cache is kept in `inferix-numba` in the temp folder.

## Video upscaling

- `POST /v1/video/upscale` takes a clip (mp4, webm or ogv) and makes it sharper and larger with
  SeedVR2 (3B or 7B, Q4 GGUF), as a job on the GPU. `GET /v1/video/upscale/jobs/:id`,
  `.../content` and `POST .../cancel` follow it, as for the other jobs.
- `ffmpeg` turns the upload into H.264 (read as the kind of file it was found to be, from disk
  only), the length and size are checked, SeedVR2's `inference_cli.py` is run offline with a
  cleared environment, and `ffmpeg` writes the result as webm or ogv with the upload's sound.

Files created: `src/config/video_upscale.rs`, `src/server/media/{video_upscale,
video_upscale_tests,video_upscale_process}.rs`, `src/server/routes/video_upscale.rs`.
Files modified: `src/config/{mod,media}.rs`, `src/server/mod.rs`,
`src/server/media/{catalog,mod,temp_sweep}.rs`, `src/server/routes/mod.rs`, `README.md`.
New config section `[media.video_upscale]`; a new model type `video-upscale` in
`/v1/media/models`; a new temp folder prefix `inferix-restore-`.

Measured on a 16 GB RTX 4070 Ti Super: 124 frames 864x480 to 1728x960 in 229 s (3B) and 285 s
(7B); sharpness 43 (3B) and 25 (7B) against 4 for a plain resize; frame-to-frame brightness
change equal to the source's. A full BiRefNet was compared with the lite model already used for
background removal and was no better, so it was not added.

Assumptions and risks:
- A 15-second clip takes about 11 minutes, and the language model is unloaded for that time.
- Clips are capped at 1280x720 and the result at 1080 on the short side and 1920 on the long side,
  so that the model and the tiles fit a 16 GB card beside the system.
- SeedVR2's program is third-party Python code. It is run offline, with a cleared environment,
  inside the job's own temp folder, and it is pinned in the setup to the commit that was tested.

## Kandinsky ImageSR for pictures

- `POST /v1/images/upscale` takes `model` (`upscaler`, the default, or `kandinsky-imagesr`) and
  `creativity` (0 to 8, Kandinsky only). Kandinsky runs on the GPU only, holds it like an image
  job, takes pictures up to about 1024x1024, and answers at the scale asked for (2 or 4).
- The upscaler trait now takes the scale; `enlarge` brings an answer of another size to the size
  asked for. A Python command shared by the PyTorch programs moved to `child_run::python`, and
  video upscaling uses it too.

Files created: `src/server/media/kandinsky_process.rs`. Files modified: `src/config/{mod,upscale}.rs`,
`src/server/media/{catalog,catalog_tests,child_run,mod,upscale,upscale_process,upscale_tests,
video_upscale_process}.rs`, `src/server/routes/upscale.rs`, `README.md`.
New config section `[media.upscale.kandinsky]`; a second `upscale` entry in `/v1/media/models`.

Measured on a 16 GB RTX 4070 Ti Super: 512 to 2048 pixels (4x) in 12 s of model time, 13 GB of
GPU memory, against 25 to 33 s on the CPU for Real-ESRGAN; on photographs it keeps whiskers, fur
and brickwork where Real-ESRGAN draws smooth shapes.

Assumptions and risks:
- Kandinsky's script is third-party Python code. It is run offline, with a cleared environment,
  inside the job's own temp folder, and pinned in the setup to the commit and weights tested.
- Its peak is about 13 GB, so it fits beside the image server but not beside the chat model.
- A model that is not set up is refused with a 400 that names the ones that are, as for video.
- Live: 1024 pixels at 4x in 56 s (15 GB in use on the card), a transparent PNG at 2x in 20 s with its transparency kept.

## Reflection removal with WindowSeat

- `POST /v1/images/reflection-removal` takes one opaque photograph (up to about 4096x4096) and
  returns it without the reflections in glass, as a PNG of the same size. It runs
  `scripts/media/reflection.py` on the GPU, holding it like an image job.
- The script loads WindowSeat's code (Apache-2.0, pinned commit), the Qwen-Image-Edit-2509
  Q4_K_S GGUF and the WindowSeat LoRA, all offline, and moves the transformer's blocks to the
  card two at a time (diffusers block-level group offloading).
- `PictureProgram` (`picture_program.rs`) is the one place that runs a Python program on a picture
  in its own temp folder; Kandinsky uses it too. `picture_reply` is shared by both routes.

Files created: `scripts/media/reflection.py`, `src/config/reflection.rs`,
`src/server/media/{picture_program,reflection,reflection_process,reflection_tests}.rs`,
`src/server/routes/reflection.rs`. Files modified: `src/config/{mod,media}.rs`,
`src/server/{mod}.rs`, `src/server/media/{catalog,catalog_tests,kandinsky_process,mod,
temp_sweep}.rs`, `src/server/routes/{mod,upscale}.rs`, `README.md`.
New config section `[media.reflection]`; a model type `reflection-removal` in `/v1/media/models`;
a new temp folder prefix `inferix-reflection-`.

Measured on a 16 GB RTX 4070 Ti Super with Inferix running: three photographs of 1024 pixels
took 46 to 56 s through the server; the same run without offloading took about 150 s a tile.
Peak GPU use was 5 to 12 GB and system memory never fell below 60 GB free.

Assumptions and risks:
- WindowSeat's script and the diffusers loader are third-party code, run offline with a cleared
  environment inside the job's temp folder, and pinned in the setup.
- It was tried on the authors' example photographs; other glass (curved, tinted) may do worse.

## Designed voices with Qwen3-TTS

- `POST /v1/audio/voices/design` makes a voice from a description and says a line in it;
  `POST /v1/audio/voices/speak` says a line in a saved voice. Both are jobs (202), followed at
  `/v1/audio/voices/jobs/:id`, with `/content` (WAV) and `/cancel`, on the GPU like an image job.
- `save_as` keeps a designed take as a clip in `[media.speech] voices_dir` (never overwriting),
  so ZipVoice and Pocket TTS see it too. Languages: Auto, English, Spanish, French, German,
  Italian, Portuguese, Russian, Chinese, Japanese, Korean.
- `scripts/media/qwen_tts.py` reads its request from a UTF-8 JSON file in the job's folder, so
  no text passes a command line, and runs offline with a cleared environment.

Files created: `scripts/media/qwen_tts.py`, `src/config/voice_design.rs`,
`src/server/media/{voice_design,voice_process,voice_design_tests}.rs`,
`src/server/routes/voice_design.rs`. Files modified: `src/config/{mod,media}.rs`,
`src/server/mod.rs`, `src/server/media/{catalog,catalog_tests,mod,speech_voices,temp_sweep}.rs`,
`src/server/routes/mod.rs`, `README.md`.
New config section `[media.voice_design]`; a model type `voice-design` in `/v1/media/models`;
a new temp folder prefix `inferix-voice-`.

Measured on a 16 GB RTX 4070 Ti Super: about 4.4 s to make 1 s of audio (the program waits on
the CPU, the GPU is about 10 % busy), 4 GB of GPU memory. Live through the server: a design in
72 s (including the model switch), a Spanish line in the saved voice in 27 s.

Assumptions and risks:
- Qwen3-TTS's package pins `transformers==4.57.3`, so it has an environment of its own.
- Only the first four jobs wait or run at once; a client sends longer batches as jobs finish.
- Only short English and Spanish lines were tried; quality of other languages is not measured.
