<p align="center">
  <img src="docs/branding/inferix-banner.png" alt="Inferix: local AI, maximum performance" width="800">
</p>

# Inferix

A local LLM inference server in Rust. Manages a `llama-server` subprocess and exposes an
OpenAI-compatible HTTP API so any tool that speaks OpenAI (Claude Code, Cursor,
Continue.dev, coding agents, etc.) can use your local models.

```
Client (7432) → Inferix → llama-server (7433)      chat, on the GPUs
                        → sd-server (7434)         images and video, borrowing the GPUs
                        → sound worker (7435)      sound effects, borrowing the NVIDIA GPU
                        → sherpa-onnx              speech, on the CPU (one run per request)
                        → trellis-cli, Python,     3D, upscaling, background removal, similarity
                          sd-cli                   (one run per request)
                        → acestep.cpp, Python      music, borrowing the NVIDIA GPU (one run per track)
```

Inferix is a **process manager + API translator + metrics layer**:
it spawns `llama-server`, health-checks it, forwards requests for both APIs,
and exposes Prometheus metrics + a hot-swap admin API. It also makes game and app assets:
[images](#image-generation), [video](#video), [3D models](#3d-models), [music](#music), [stems](#stems), [notes](#note-by-note-editing),
[speech](#speech) and [sound effects](#sound-effects).

Phase logs are in [`aiChangeLog/`](aiChangeLog/); the full plan is in [`docs/plan.md`](docs/plan.md).

## Features

**The server**

- Manages a `llama-server` process: health checks, restart on a crash, a hot-swap admin API
- OpenAI-compatible `/v1/chat/completions` and Anthropic-compatible `/v1/messages`, streaming, with native tool calls, images and reasoning on both
- Named models (`[[models]]`), each with its own devices, llama.cpp build (CUDA or Vulkan), context, batch sizes and sampling; a request picks one by the `model` field, with an idle guard against mid-session switches, and a failed switch starts the previous model again
- Multi-GPU: split a model across cards, or run one on the NVIDIA card with CUDA and the Arc card with Vulkan
- KV cache types and optional speculative decoding (both through llama.cpp)
- Network access with an API key and origin checks; Prometheus metrics (`/metrics`); daily rolling logs; optional full conversation logging
- An interactive terminal chat (`run`) through the embedded backend

**Advice for apps and harnesses**

- Which text model suits a task (`/v1/models/recommend`), and which model to use for each image, video, speech, music or other capability (`/v1/capabilities`, `/v1/recommend`), from measured results, with licence categories; see [what to use](docs/what-to-use.md)
- Model evaluation scripts (`scripts/eval`): speed, recall, jobs, pages and image tests, with blind ranking

**Game and app assets**

- Image generation (`/v1/images/generations`), borrowing the GPUs
- Image editing (`/v1/images/edits`): references, `strength`, `rotate`
- Masked edits: change one area of a picture, every pixel outside it unchanged
- Select things in a picture (`/v1/images/segment`): by name ("the knight's helmet"), by box or by click, with SAM 3, giving a mask ready for masked edits
- Upscaling (`/v1/images/upscale`) with Real-ESRGAN on the CPU or the GPU, or with Kandinsky ImageSR for real detail in photographs, or with WinkyUpscaler on the CPU, keeping transparency
- Reflection removal (`/v1/images/reflection-removal`): glass and window reflections taken out of a photograph, with WindowSeat
- Style LoRAs by name, per request
- 3D models from a picture or a prompt (`/v1/3d/generations`): textured `.glb` props for Godot, with TRELLIS.2 or TripoSR
- Picture similarity with DINOv3 (`/v1/images/similarity`), on the CPU: does this edit still look like my character?
- Tileable textures for games: `"tileable": true` on a generation
- Transparent pictures: background removal on the CPU, and sprites generated already cut out
- Video (`/v1/video/generations`): clips from a prompt or a picture, as jobs, in WebM or Ogg Theora (for Godot); LTX-2.5, or MiniMax H3 with stereo sound
- [Video upscaling](#video-upscaling) (`/v1/video/upscale`): SeedVR2 makes a generated clip sharper and larger, as a job, in WebM or Ogg Theora
- Speech (`/v1/audio/speech`): Kokoro, 49 voices in 8 languages, CPU
- Cloned voices from a reference clip: ZipVoice and Pocket TTS
- [Designed voices](#designed-voices) (`/v1/audio/voices/design`): describe a character in words, hear them say a line in English, Spanish and eight more languages, keep the voice and speak new lines in it, as jobs on the GPU (Qwen3-TTS)
- Music (`/v1/audio/music`): ACE-Step 1.5 XL with optional lyrics, up to 10 minutes, seamless loops, as WAV or Ogg (for Godot); Stable Audio Open and MusicGen for variety
- Music from music you have: [extend a clip, replace part of it, restyle it, make a new tune that matches it, or merge two clips](#working-from-a-clip) with a written transition
- [Add an instrument](#adding-an-instrument) to a track (drums, bass, strings and more), returned as a track of its own
- [Stems](#stems) (`/v1/audio/stems`): split any song into vocals, drums, bass and the rest with Demucs, on the CPU while chat keeps running
- [Note-by-note editing](#note-by-note-editing) (`/v1/audio/midi`, `/v1/audio/notes`): get the notes of a melody or bass line as JSON or MIDI, change some, and have only those bars replaced in the recording; drum kits too, and notes can be played with no recording at all
- Sound effects (`/v1/audio/sfx`): Stable Audio Open or MOSS-SoundEffect, borrowing the NVIDIA GPU
- `/v1/media/models`: models on offer, GPU holder and memory

## Platform Support

| Platform | GPU Backend | Notes |
|----------|------------|-------|
| Windows | Vulkan (Intel Arc, NVIDIA) | Primary dev platform — `run.ps1` |
| Windows | CUDA (NVIDIA) | `--features cuda` for embedded llama-cpp-2 `run`/`bench` |
| Linux | Vulkan / CUDA | Same feature flags |
| macOS (Apple Silicon) | Metal | `--features metal` |
| Any | CPU-only | Default build — no GPU features |

**The default Rust build is CPU-only** and has no GPU dependencies. GPU acceleration
is handled entirely inside the `llama-server` binary; Inferix itself does
not need GPU feature flags to run in proxy mode.

## Hardware (Primary Dev Machine)

- Intel Arc Pro B70, 32 GB VRAM (`Vulkan1`)
- RTX 4070 Ti Super, 16 GB VRAM (`Vulkan0`)
- Intel i7-14700K, 128 GB RAM, Windows 11

The default model is split across both cards; mixture-of-experts models run on the CUDA build with
`CUDA0` and `Vulkan1`. See [Tested Models](#tested-models).

## Build Prerequisites

**All platforms — required:**
```sh
rustup update stable
```
No other dependencies for a CPU-only build (`cargo build`).

---

**Windows — CUDA for embedded `run`/`bench` (`--features cuda`):**

| Component | Version | Notes |
|-----------|---------|-------|
| [CUDA Toolkit](https://developer.nvidia.com/cuda-downloads) | 12.x (12.6 recommended) | 13.x untested with llama.cpp |
| [LLVM](https://github.com/llvm/llvm-project/releases) | Any recent (22.x tested) | Required by bindgen |
| Visual Studio Build Tools | 2022 (17.x) | MSVC linker + Windows SDK |

After installing LLVM, `.cargo/config.toml` already points `LIBCLANG_PATH` to
`C:/Program Files/LLVM/bin`. If you installed LLVM elsewhere, update that path.

---

**macOS — Metal (`--features metal`):**
```sh
xcode-select --install   # Metal SDK ships with Xcode CLT
```

---

**Linux — CUDA (`--features cuda`):**
```sh
sudo apt install build-essential libclang-dev
# + CUDA Toolkit 12.x from NVIDIA
```

## Quick Start

### 1. Get a Vulkan-capable llama-server binary

Download a pre-built Vulkan binary from the llama.cpp releases page, or build
one yourself:

```sh
git clone https://github.com/ggml-org/llama.cpp
cmake -B build -DGGML_VULKAN=ON
cmake --build build --config Release -j
# Binary: build/bin/Release/llama-server.exe (Windows)
```

Or use `scripts/build-backend.ps1` to build the Vulkan variant:

```powershell
.\scripts\build-backend.ps1
```

Optional: a CUDA build of llama.cpp (`-DGGML_CUDA=ON`) for mixture-of-experts models, which read
up to 79% faster with CUDA on the NVIDIA card and Vulkan on the Arc card. A model uses it through
its own `binary_path` in `[[models]]`; see [The default setup](#the-default-setup).

### 2. Configure

Copy the example file, then edit your copy (`config.toml` is gitignored):

```powershell
Copy-Item config.example.toml config.toml
```

```toml
[backend]
binary_path = "C:/llama/llama-server.exe"   # path to your llama-server binary
internal_port = 7433

[model]
model_path = "/path/to/your-model.gguf"
main_gpu = 1          # primary GPU index (Vulkan device enumeration)
tensor_split = [16.0, 32.0]   # proportional VRAM split across GPUs
context_size = 32768
```

To keep several configurations, pass one with `--config <file>`. The file replaces
`config.toml`; settings are not merged.

### 3. Build and run

```powershell
# Windows: builds if needed, then starts the server with config.toml
.\run.ps1
.\run.ps1 -Config other.toml      # another configuration
.\run.ps1 --port 7500             # extra `serve` options
```

```sh
# macOS / Linux, or without the script (`--config` goes before `serve`)
cargo run --release -- --config config.toml serve
```

The server is ready when it logs `API server listening`; loading a large model can
take a minute or more. Check it from another window, and stop it with Ctrl+C:

```powershell
Invoke-RestMethod http://127.0.0.1:7432/health
```

Only one Inferix can run at a time. Stop it before rebuilding: Windows cannot
replace a running program. If it stops during startup, the reason is printed in
its window and written to the log file.

On Windows, the programs Inferix starts (`llama-server`, `sd-server` and the workers)
end with it, also when you close its window or end it from the Task Manager. Elsewhere,
stop Inferix with Ctrl+C; a program left behind still holds its port, and Inferix
names the port when it cannot start.

### Other commands

```sh
# List available models (scans models_dir from config.toml)
cargo run --release -- list

# Interactive chat via embedded llama-cpp-2 (requires --features cuda/metal)
cargo run --release --features cuda -- run
```

## Configuration Reference

Full `config.toml` settings:

**`[server]`**

| Setting | Default | Description |
|---------|---------|-------------|
| `port` | `7432` | External API port |
| `host` | `127.0.0.1` | Bind address; see [Network Access](#network-access) |
| `max_concurrent_requests` | `4` | Request concurrency limit |
| `api_key` | unset | Key other devices must send; without it they are refused |
| `allowed_origins` | `[]` | Website origins accepted besides this machine's |

**`[backend]`**

| Setting | Default | Description |
|---------|---------|-------------|
| `binary_path` | — | Path to `llama-server` executable |
| `internal_port` | `7433` | Port llama-server listens on |
| `variant` | `llama_server` | Only `llama_server` is supported |
| `extra_flags` | `[]` | Extra CLI flags passed verbatim to llama-server |
| `restart_on_crash` | `true` | Auto-restart subprocess on unexpected exit |
| `startup_timeout_secs` | `180` | Max seconds to wait for llama-server `/health` |
| `temperature` / `top_p` / `min_p` / `top_k` | unset | Sampling used when the request omits it. Unset `temperature` and `top_p` become 0.6 and 0.95; unset `top_k` and `min_p` are left to llama-server (`top_k` 40) |

**`[model]`**

| Setting | Default | Description |
|---------|---------|-------------|
| `model_path` | — | Path to the default `.gguf` model file |
| `models_dir` | `models` | Root directory scanned by the `list` command and model auto-discovery |
| `devices` | `[]` | Devices to use (`--device`), named as in `llama-server --list-devices`. Empty = all |
| `main_gpu` | `-1` | Primary GPU, as an index into `devices` (`-1` = auto) |
| `tensor_split` | `[]` | Per-device weights for multi-GPU splitting, in `devices` order. Use with `main_gpu = -1` |
| `context_size` | `262144` | Max context window in tokens |
| `batch_size` | `512` | Prompt evaluation batch size |
| `ubatch_size` | llama-server default | Physical batch size (`--ubatch-size`); replaces the same flag in `extra_flags` |
| `threads` | half CPUs | CPU threads for non-GPU ops |
| `n_gpu_layers` | `-1` | Layers offloaded to GPU (`-1` = all) |
| `default_models` | none | Names from `[[models]]`, best first. Startup loads the first one whose files are all present (model, drafter, vision projector and the `llama-server` program) and goes on to the next when a launch fails; see [Startup preference list](#startup-preference-list). Without it, startup uses `model_path` and `[backend]` as given |
| `default_model` | none | One name from `[[models]]`; the same as a `default_models` list of one |
| `model_idle_timeout_secs` | `1800` | Seconds of inactivity before a client-requested model switch is allowed. Prevents mid-session reloads. Set `0` to disable. |

**`[kv_cache]`**

| Setting | Default | Description |
|---------|---------|-------------|
| `type_k` / `type_v` | `f16` | KV cache data types, such as `f16`, `q8_0` or `q4_0` |
| `strategy` | `llama_native` | Only `llama_native` is supported |
| `memory_budget_mb` | llama-server default | Host RAM for the prompt cache (`--cache-ram`) |

Keep the default `f16` unless memory is short. `q4_0` is reported to badly damage the answers of
some models, mostly through `type_k`; if you need a smaller cache, try `q8_0` first.

**`[logging]`**

| Setting | Default | Description |
|---------|---------|-------------|
| `log_dir` | `logs` | Directory for rolling log files (created if absent) |
| `log_retention_days` | `7` | Delete log files older than N days at startup. `0` = keep forever. |
| `file_log_level` | `info` | Log level for the file appender. Accepts `RUST_LOG` syntax. |
| `stdout_log_level` | `info` | Log level for stdout. Overridden by `RUST_LOG` env var. |
| `log_conversations` | `false` | When `true`, write full prompt + response to `conversations.<date>.jsonl`. |

**`[media]`** (image generation; see [Image Generation](#image-generation))

| Setting | Default | Description |
|---------|---------|-------------|
| `sd_server_path` | unset | The `sd-server` program of stable-diffusion.cpp. Unset turns images off |
| `internal_port` | `7434` | Port `sd-server` listens on, on this machine only |
| `quiet_period_secs` | `60` | Seconds without an image job before chat may take the GPUs back |
| `startup_timeout_secs` | `600` | Longest wait for `sd-server` to start |
| `request_timeout_secs` | `900` | Longest wait for one image job (the first on a model includes loading it) |
| `ffmpeg_path` | unset | The `ffmpeg` program, built with `libtheora`. Unset turns `ogv` video output off |
| `theora_quality` | `7` | Ogg Theora quality, 0 to 10 |

`[[media.models]]` has one entry per image or video model: `name`, `kind` (`image` by
default, or `video`), `args` (the `sd-server` arguments that load it) and `accepts_guidance`
(default `false`). A video model may add a `[media.models.video]` table of limits; see
[Video](#video). An image model may add a `[media.models.sizes]` table; see
[Picture sizes](#picture-sizes).

**`[media.segment]`** (see [Selecting things in a picture](#selecting-things-in-a-picture))

| Setting | Default | Description |
|---------|---------|-------------|
| `python` | unset | Python with `torch`, `transformers` (with SAM 3) and `pillow`. Unset turns segmentation off |
| `weights` | unset | The SAM 3 folder (Hugging Face layout) |
| `worker` | `scripts/media/segment_worker.py` | The worker script |
| `internal_port` | `7436` | Port the worker listens on, on this machine only |
| `startup_timeout_secs` | `600` | Longest wait for the worker to load the model (a cold first read of 3.4 GB took a minute) |
| `request_timeout_secs` | `120` | Longest wait for one request |
| `max_instances` | `8` | Most instances one name may return |
| `threshold` | `0.5` | Score an instance needs to be returned |

**`[media.speech]`** (see [Speech](#speech))

| Setting | Default | Description |
|---------|---------|-------------|
| `program` | unset | `sherpa-onnx-offline-tts`, version 1.x. Unset turns speech off |
| `model_dir` | unset | Folder of the Kokoro multi-language v1.0 model (plain ASCII path) |
| `threads` | `8` | Processor threads for one request |
| `default_voice` | `af_heart` | Voice used when a request names none |
| `timeout_secs` | `300` | Longest wait for one request |
| `voices_dir` | unset | Folder of reference clips for cloned voices |
| `zipvoice_dir` / `zipvoice_vocoder` | unset | ZipVoice model folder and `vocos_24khz.onnx` |
| `pocket_dir` | unset | Pocket TTS model folder |
| `clone_model` | `zipvoice` | Used when a request names a clip but no model |

**`[media.music.ace]`** (see [Music](#music))

| Setting | Default | Description |
|---------|---------|-------------|
| `bin_dir` | unset | Folder with `ace-lm` and `ace-synth` from acestep.cpp. Unset turns ACE-Step off |
| `model_dir` | unset | Folder with the GGUF weights |
| `device` | `CUDA0` | Device the programs run on, as acestep.cpp names it |
| `lm` | `acestep-5Hz-lm-4B-Q8_0.gguf` | File name of the model that composes |
| `lm_small` | `acestep-5Hz-lm-1.7B-Q8_0.gguf` | File name of the smaller planner; `planner: 1.7b` is offered if it is there |
| `xl` | `acestep-v15-xl-turbo-Q8_0.gguf` | File name of the XL model; `ace-step-xl` is offered if it is there |
| `xl_sft` | `acestep-v15-xl-sft-Q8_0.gguf` | File name of the XL SFT model; `ace-step-xl-sft` is offered if it is there |
| `standard` | `acestep-v15-turbo-Q8_0.gguf` | File name of the standard model; `ace-step` is offered if it is there |
| `timeout_secs` | `600` | Longest wait for each of the two programs |

**`[media.music.musicgen]`**

| Setting | Default | Description |
|---------|---------|-------------|
| `python` | unset | Python with `torch` (CUDA), `transformers`, `soundfile`. Unset turns MusicGen off |
| `model_dir` | unset | Folder of the MusicGen model, in the `transformers` layout |
| `script` | `scripts/media/musicgen.py` | The script that runs it |
| `timeout_secs` | `300` | Longest wait for one track |

Stable Audio Open is offered for music wherever `[media.sfx]` sets it up.

**`[media.music.notes]`** (see [Note-by-note editing](#note-by-note-editing))

| Key | Default | Description |
|---|---|---|
| `python` | unset | Python with `basic-pitch` and `tinysoundfont`. Unset turns note editing off |
| `soundfont` | unset | The General MIDI SoundFont (`.sf2`) that plays edited notes; a request can name it `default` |
| `soundfonts` | none | More SoundFonts a request can choose by name: a table of `name = "path/to/file.sf2"` |
| `script` | `scripts/media/notes.py` | The script that runs both |
| `timeout_secs` | `300` | Longest wait for one request |

**`[media.video_upscale]`** (see [Video upscaling](#video-upscaling))

| Key | Default | Description |
|---|---|---|
| `python` | unset | Python with CUDA PyTorch and SeedVR2's requirements. Unset turns video upscaling off |
| `code_dir` | unset | The folder with SeedVR2's `inference_cli.py` |
| `model_dir` | unset | The folder with the weights |
| `model_3b` | `seedvr2_ema_3b-Q4_K_M.gguf` | The 3B model's file; offered when it is in `model_dir` |
| `model_7b` | `seedvr2_ema_7b-Q4_K_M.gguf` | The 7B model's file; offered when it is in `model_dir` |
| `timeout_secs` | `3600` | Longest wait for one clip |

**`[media.music.stems]`** (see [Stems](#stems))

| Key | Default | Description |
|---|---|---|
| `python` | unset | Python with `demucs` and `soundfile`. Unset turns stems off |
| `model_dir` | unset | The `HF_HOME` folder that holds the HTDemucs weights |
| `script` | `scripts/media/stems.py` | The script that runs it |
| `threads` | `8` | CPU threads it may use. `0` leaves it to PyTorch |
| `timeout_secs` | `900` | Longest wait for one track |

**`[media.sfx]`** (see [Sound effects](#sound-effects))

| Setting | Default | Description |
|---------|---------|-------------|
| `python` | unset | Python with `torch` (CUDA), `diffusers`, `soundfile`. Unset turns Stable Audio Open off |
| `model_dir` | unset | Folder of Stable Audio Open 1.0 in the `diffusers` layout |
| `worker` | `scripts/sfx/sfx_worker.py` | The worker script |
| `internal_port` | `7435` | Port the worker listens on, on this machine only |
| `startup_timeout_secs` | `600` | Longest wait for the worker to load the model (a cold first load took over 3 minutes) |
| `request_timeout_secs` | `300` | Longest wait for one clip |
| `default_steps` | `100` | Denoising steps when a request sets none |
| `max_seconds` | `47` | Longest clip (the model's limit) |

**`[media.sfx.moss]`** turns on MOSS-SoundEffect v2.0 (it needs a Python environment of its own)

| Setting | Default | Description |
|---------|---------|-------------|
| `python` | unset | Python with CUDA `torch`, `transformers` 4.57.1, `diffusers` 0.37.1 and `descript-audiotools` |
| `model_dir` | unset | Folder of `OpenMOSS-Team/MOSS-SoundEffect-v2.0` |
| `code_dir` | unset | A clone of `OpenMOSS/MOSS-TTS` (tested at commit `6d24d68`) |
| `startup_timeout_secs` | `600` | Longest wait for loading. From a hard disk a cold load can take longer: about 8 minutes of it was measured before the GPU was touched |
| `default_steps` | `50` | Denoising steps when a request sets none |
| `max_seconds` | `30` | Longest clip (the model's limit) |
| `latent_margin_seconds` | `4` | Seconds added to a clip's length to size the model's working latent |

Keep the model, the code and the Python environment on an SSD if you can. While either sound
model loads, the log shows a `[load]` line at each step, so a load that runs out of time shows
where it was.

**`[profiles]`** (measured advice for apps; see
[Choosing a model](#choosing-a-model) and
[Choosing what to use for a capability](#choosing-what-to-use-for-a-capability))

| Setting | Default | Description |
|---------|---------|-------------|
| `file` | unset | `model-profiles.json` from `jobs export`; unset turns `/v1/models/profiles` and `/v1/models/recommend` off |
| `capabilities_file` | unset | `capability-profiles.json` from `capabilities export`; unset turns `/v1/capabilities` and `/v1/recommend` off |

Both files are read on every request, so a new export needs no restart.

**`[[models]]`** (array — one entry per named model)

| Setting | Required | Description |
|---------|----------|-------------|
| `name` | Yes | Short identifier used as the OpenAI `model` field |
| `path` | Yes | Absolute path to the `.gguf` file |
| `base` | No | Makes this an add-on of that entry; see below |
| `adapter` | With `base` | The GGUF add-on (LoRA) file |
| `adapter_scale` | No | How strongly an add-on is applied when asked for, above 0; `1.0` if unset |
| `context_size` | No | Overrides `[model] context_size` for this model |
| `n_gpu_layers` | No | Overrides `[model] n_gpu_layers` |
| `main_gpu` | No | Overrides `[model] main_gpu` |
| `batch_size` | No | Overrides `[model] batch_size` |
| `ubatch_size` | No | Overrides `[model] ubatch_size` |
| `devices` | No | Devices for this model * |
| `tensor_split` | No | Multi-GPU weights for this model * |
| `mmproj_path` | No | Vision projector for this model * |
| `binary_path` | No | Overrides `[backend] binary_path` |
| `type_k` / `type_v` | No | Override the `[kv_cache]` types |
| `memory_budget_mb` | No | Overrides `[kv_cache] memory_budget_mb` |

\* `mmproj_path`, `devices`, `main_gpu` and `tensor_split` belong to one model
file. They are inherited from `[model]` only when the entry's `path` is the
`[model] model_path` file.

`[models.load]` overrides the `[backend]` speculative-decoding, chat-template and
sampling settings (including `top_k`) and appends its own `extra_flags`.

**Add-on entries.** An entry with `base` and `adapter` runs on the base entry's
loaded model, so switching between the two names needs no reload. The add-on applies
only to a request that names it exactly (case ignored); every other request,
whatever it sends in `lora`, gets the base model. Give it the base's `path` and no
other setting than `adapter_scale`, if the add-on's author recommends a strength other
than 1.0. The loaded add-on costs the base model no writing speed until it is
used, and each keeps its own prompt cache.

Every model switch, including `/v1/admin/load`, starts from the settings read at
startup, so one model's overrides never carry over to the next. Restart Inferix
after editing the config file.

There is no request time limit: reading a very long prompt can take minutes.

## API Endpoints

### Inference

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/v1/chat/completions` | OpenAI-compatible chat (streaming + non-streaming) |
| `POST` | `/v1/messages` | Anthropic-compatible chat (streaming + non-streaming) |
| `GET` | `/v1/models` | List models; `"active": true` marks the one that is loaded (the entry whose file is the loaded file); `"available"` is `false`, with `"unavailable_reason"`, for an entry with a missing file |
| `GET` | `/v1/models/profiles` | What the tests found about each model (optional, see [Choosing a model](#choosing-a-model)) |
| `GET` | `/v1/models/recommend` | Models ranked for a task (optional) |
| `GET` | `/v1/capabilities` | What this server can do now and the top 3 models for each, with licence, time and settings (optional, see [Choosing what to use](#choosing-what-to-use-for-a-capability)) |
| `GET` | `/v1/recommend` | `?capability=image.edit` ranks the models for one capability; `?task=code-review` answers as `/v1/models/recommend` (optional) |

### Media

| Method | Path | Description |
|--------|------|-------------|
| `POST` | `/v1/images/generations` | Make an image; swaps the GPUs to `sd-server` (see [Image Generation](#image-generation)) |
| `POST` | `/v1/images/edits` | Edit one to four pictures (multipart) |
| `POST` | `/v1/images/background-removal` | A transparent PNG of a picture's subject; CPU (see [Transparent pictures](#transparent-pictures)) |
| `POST` | `/v1/images/reflection-removal` | A photograph without the reflections in glass (see [Reflection removal](#reflection-removal)) |
| `POST` | `/v1/images/upscale` | A picture at 2x or 4x its size; CPU or GPU (see [Upscaling](#upscaling)) |
| `POST` | `/v1/images/segment` | A mask of what a name, a box or a click selects, ready for masked edits; GPU (see [Selecting things in a picture](#selecting-things-in-a-picture)) |
| `POST` | `/v1/images/similarity` | How alike pictures look to a reference picture; CPU (see [Picture similarity](#picture-similarity)) |
| `POST` | `/v1/3d/generations` | Start a 3D job from a picture or a prompt (202); follow it at `/v1/3d/jobs/{id}`, fetch the `.glb` at `.../content`, stop it at `.../cancel` (see [3D models](#3d-models)) |
| `POST` | `/v1/video/generations` | Start a video job (202); follow it at `/v1/video/jobs/{id}`, fetch the WebM at `.../content`, stop it at `.../cancel` (see [Video](#video)) |
| `POST` | `/v1/video/upscale` | Start a job that makes a clip sharper and larger (202); follow it at `/v1/video/upscale/jobs/{id}`, fetch the clip at `.../content`, stop it at `.../cancel` (see [Video upscaling](#video-upscaling)) |
| `POST` | `/v1/audio/voices/design`, `/v1/audio/voices/speak` | Start a job that makes a voice from a description, or speaks a line in a saved voice (202); follow it at `/v1/audio/voices/jobs/{id}`, fetch the WAV at `.../content`, stop it at `.../cancel` (see [Designed voices](#designed-voices)) |
| `POST` | `/v1/audio/speech` | Speak text with Kokoro; returns WAV; CPU only (see [Speech](#speech)) |
| `GET` | `/v1/media/models` | Media models, voices, which one holds the GPU, GPU memory (see [Media models](#media-models)) |
| `POST` | `/v1/audio/sfx` | Make a sound effect; swaps the NVIDIA GPU to a Python worker (see [Sound effects](#sound-effects)) |
| `POST` | `/v1/audio/stems` | Split a track into vocals, drums, bass and other (202); follow it at `/v1/audio/stems/jobs/{id}`, fetch each at `.../content/{stem}`, stop it at `.../cancel` (see [Stems](#stems)) |
| `POST` | `/v1/audio/midi` | The notes in a melody or bass line, as JSON or a MIDI file (see [Note-by-note editing](#note-by-note-editing)) |
| `POST` | `/v1/audio/notes` | A recording with some of its bars replaced by edited notes, or notes (drum kits too) played over silence with no recording (see [Note-by-note editing](#note-by-note-editing)) |
| `GET` | `/v1/audio/notes/instruments` | Every `instrument` that can be sent: the 128 General MIDI programs (with group and short name), the drum kits and the drum pitch range |
| `POST` | `/v1/audio/perform` | Play a guide WAV again as a real instrument, as a music job (202); see [Playing a guide](#playing-a-guide-as-a-real-instrument) |
| `POST` | `/v1/audio/music` | Start a music job: a track, a song with lyrics or a seamless loop (202); follow it at `/v1/audio/music/jobs/{id}`, fetch the WAV or Ogg at `.../content`, stop it at `.../cancel` (see [Music](#music)) |

All use the same API key rules as the rest ([Network Access](#network-access)). Each
returns 404 until it is configured.

`/v1/chat/completions` forwards the request to llama-server as received,
including `tools`, `tool_choice`, images and earlier `reasoning_content`, and
returns its `tool_calls` and `reasoning_content`. Inferix only fills in omitted
`max_tokens` and sampling values, and replaces the reply's `id` and `model`.
Errors from llama-server keep their status and body. Two exceptions: a client's
`reasoning_effort` is ignored (set it per model in the config), and tool calls
need a llama-server build and model template that support them.

`/v1/messages` forwards to llama-server's own Anthropic endpoint in the same
way. Tool calls come back as `tool_use` blocks and reasoning as `thinking`
blocks. Inferix also:

- sends `system` messages inside `messages` as user messages;
- applies `tool_choice` `none` and a named tool by limiting the tools offered;
- leaves out tools without an `input_schema` (web search and other tools that
  Anthropic defines);
- ignores `output_config.effort`;
- closes each reply block before the next one starts, reports `stop_sequence`
  when a stop sequence ended the reply, and returns errors in the Anthropic
  shape.

llama-server drops content blocks it does not know, such as `document`, without
an error. `/v1/messages/count_tokens` is not served. Both routes accept request
bodies up to 64 MB.

### Observability

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/health` | Rich JSON health — llama-server status, uptime, and the `startup` block (first choice, loaded model, skipped models with reasons) |
| `GET` | `/metrics` | Prometheus text metrics — TPS, TTFT, GPU stats |
| `GET` | `/v1/admin/stats` | Histogram JSON — p50/p95/p99 TPS and TTFT |

### Admin

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/v1/admin/status` | Subprocess PID, uptime, config snapshot |
| `POST` | `/v1/admin/restart` | Gracefully restart the llama-server subprocess |
| `POST` | `/v1/admin/load` | Hot-swap model: `{"model_path": "/path/to/new.gguf"}` |

## Network Access

By default only programs on the same machine can connect (`host = "127.0.0.1"`).
Every request is checked:

| Request | Result |
|---------|--------|
| From this machine, from a program | Allowed, no key needed |
| From a web page served by this machine (`localhost`, `127.0.0.1`, `[::1]`) | Passes the website check |
| From any other web page | Refused (403), unless its origin is in `allowed_origins` |
| From another device with the `api_key` | Allowed |
| From another device without it | Refused (401, or 403 if no `api_key` is set) |

A web page is recognized by the `Origin` header browsers send. A request is from
this machine only if it connects over loopback (`127.0.0.1` or `::1`); one sent
to the machine's network address needs the key, even from the machine itself.
`allowed_origins` is for apps that send an origin of their own. It does not make
Inferix usable from a browser page elsewhere: Inferix sends no CORS headers.
Do not list `"null"`: sandboxed frames on any website send it.

### Using it from another device

1. Make a key, for example in PowerShell: `[guid]::NewGuid().ToString("N")`
2. Set both in `config.toml`, then restart Inferix:

   ```toml
   [server]
   host    = "0.0.0.0"        # accept connections from the network
   api_key = "your-long-random-key"
   ```

3. Allow the port through the firewall, for your own private network only. On
   Windows, in an Administrator PowerShell:

   ```powershell
   New-NetFirewallRule -DisplayName "Inferix" -Direction Inbound -Protocol TCP `
       -LocalPort 7432 -Action Allow -Profile Private -RemoteAddress LocalSubnet
   ```

   If Windows also asks whether to allow `inferix.exe`, allow private networks
   only. Cancelling that prompt adds a rule that blocks it.

4. In the client on the other device, use `http://<server address>:7432/v1` for
   the OpenAI API (without `/v1` for the Anthropic API) and give it the key: Pi's
   `apiKey`, or `ANTHROPIC_AUTH_TOKEN` for Claude Code. Inferix reads
   `Authorization: Bearer <key>` and `x-api-key`.

Keep this to a network you trust. The connection is plain HTTP, so the key and
the conversations travel unencrypted. Do not put a proxy or tunnel on this
machine in front of Inferix: what it forwards arrives over loopback and needs no
key. llama-server's own port stays on this machine.

## Dynamic Model Selection

Agents select a model by passing its name as the OpenAI `model` field in any request:

```json
{ "model": "Qwen4-35B-A3B", "messages": [...] }
```

### Name Resolution Order

1. **Exact match** — `name` in `[[models]]` config array
2. **Substring match** — any `[[models]]` entry whose `name` contains the requested string
3. **File-stem scan** — walks `models_dir` looking for a `.gguf` whose filename contains the requested string
4. **Fallback** — unknown name → serve with the currently loaded model (no switch)

### Auto-Switch Flow

When a recognized model name differs from the currently loaded one:

1. Server returns **HTTP 503** with a `Retry-After` header (15 s) immediately
2. Background task kills the old llama-server, starts a new one with the resolved model's settings
3. Client retries after the `Retry-After` time; a large model can take longer, and the client then gets another 503
4. While switching, all requests return 503 until the new model passes `/health`

### Startup preference list

`[model] default_models` names the models to start with, best first:

```toml
[model]
default_models = ["Muse-Glimmer-1.5-30B-Q8-dflash", "Muse-Glimmer-1.5-30B-dflash", "Muse-Glimmer-1.5-30B"]
```

Each entry must be a `[[models]]` name. Before launching, Inferix checks that the entry's
files exist: the model (every part of a split model), the drafter (`draft_model`), the
vision projector (`mmproj_path`) and the `llama-server` program. An entry with a missing file
is skipped with a reason that names the file, not its folder, and the next entry is tried.
An entry that is present but fails to start is skipped the same way. When nothing can start,
Inferix stops and lists every reason. Without the list, startup is unchanged.

Clients can see what happened:

- `GET /health` has a `startup` block: `wanted` (the first choice), `loaded`, `fell_back` and
  `skipped`, a list of `{"model", "reason"}`.
- `GET /v1/models` marks every `[[models]]` entry with `"available": true` or `false`, and an
  unavailable one has `"unavailable_reason"`.
- While the server runs a later choice, every `/v1/` reply carries a header such as
  `X-Inferix-Fallback: wanted=Muse-Glimmer-1.5-30B-Q8-dflash; using=Muse-Glimmer-1.5-30B; reason=drafter file dflash-Muse-Glimmer-1.5-30B-Q4_K_M.gguf not found`.
  It goes away when a client switches to another model.
- A request that names an unavailable model is not served by another one. It gets 404
  (`model_unavailable` for `/v1/chat/completions`, `not_found_error` for `/v1/messages`) with the
  reason and the list of available models.

### Idle Guard

To prevent mid-session reloads when an agent sends a different `model` string across turns, client-requested switches are blocked if the model was used within the last `model_idle_timeout_secs` seconds (default: 30 minutes).

```toml
[model]
model_idle_timeout_secs = 1800   # 30 minutes; set 0 to disable
```

The admin `POST /v1/admin/load` endpoint always bypasses the idle guard.

### When a switch fails

If the new model does not start, Inferix starts the previous one again, so the server
is never left empty; the switch still reports the error (admin load answers 500 with the
reason). A `llama-server` that dies within 5 seconds of launch is launched again, up to
three times; one that loads for a while and then exits is not retried.

While an image model holds the GPUs, chat requests get 503 with `Retry-After` until the
image jobs have been quiet for `quiet_period_secs`. The 503 says why. Its `Retry-After` is 30
while media jobs are waiting or running, the time left of the quiet period (5 to 60 s), or 15
while a model loads, and the OpenAI-style error body carries a `code` (`media_jobs_running`,
`waiting_for_quiet_period` or `model_loading`) and `retry_after_seconds`. Each held request is
logged as `chat request held`. A queue of jobs that never goes quiet for a minute keeps chat held
until it ends, plus the load time of the language model (one to three minutes).

### Choosing a model

An app or agent can ask Inferix which model suits a task, from measured results rather
than guesses. The test harness (`scripts/eval`, see [docs/testing.md](docs/testing.md))
writes `model-profiles.json`; point Inferix at it and keep it next to `config.toml`:

```toml
[profiles]
file = "model-profiles.json"   # read on every request: a new export needs no restart
```

`GET /v1/models/profiles` returns the file with each model's current state:
`current`, `stale` (a model file's size differs from the tested one), `untested` or
`not_in_config`, and whether it is loaded. `?model=NAME` returns one. Each profile has
the speed at 98K and 188K tokens, load time, job verdicts with counts and median
tokens and seconds, the roles the model is fit, not fit or untested for, the settings
it was tested with, and caveats. A role is fit only when every one of its jobs came out
good in both test batches; a role marked `rules_only` was judged by automatic rule
checks, not by reading.

`GET /v1/models/recommend?task=code-review&context=128000&max_load_s=90&prefer=quality`
ranks the models that qualify. `task` is a word from the file's task table (`agent-coding`,
`code-review`, `planning`, `reasoning`, `extraction`, `summarize`, `factual-qa`,
`classify`, `format-strict`, `story`, `safe-with-untrusted-text`); an unknown word gets
400 with the list. `context` is the window the task needs, `max_load_s` the longest wait
to load (a loaded model costs 0), and `prefer` is one of:

| `prefer` | Order |
|---|---|
| `quality` | The owner's curated order for the role (see below). **The default whenever the profile file has an order**, so an agent can take the first model without judging. A model missing from the order comes last, marked "not in the curated quality order" |
| `time` | Least time per attempt at the role's jobs, thinking included. The default only when the file has no curated order |
| `speed` | Highest reply tokens per second |

`time` and `speed` only measure effort: a weaker model that passes a role's jobs quickly
can come first (GLM-4.7-Flash passes the tools job fastest and used to rank first for
`agent-coding`). When the order is `time` or `speed` and the curated first choice differs,
the reply adds `curated_first` (model, basis, note) so a client sees the disagreement.

The reply lists `ranked` models with their figures, `switch_cost_s`, `quality_rank`, the
`basis` of the curated place and notes, plus `ordered_by`, and `excluded` models with the
reason for each. A model that cannot start (a missing model, drafter or projector file) is
excluded as `unavailable`. Without a profile file both routes answer `{"configured": false}`.

**The curated order.** `scripts/eval/quality-notes.toml` holds the owner's judgement, one
ordered list per role (`coding agent`, `code reviewer`, `daily driver`, `research analyst`,
`fast sub-agent`, `story writer`, `agent safety`) and `default` for any other. Each entry says
what its place rests on (job results, blind tests, the Hugging Face Local LLM Leaderboard).
`jobs export` copies it into the profile file as `quality_order`, rejecting unknown models,
duplicates and entries without a basis. Edit it after a blind round, a new model or a
leaderboard change; Inferix reads the result and applies no judgement of its own. A model that
is the same weights run another way (another quant, a drafter) can say
`profile_from = "<tested model>"` in `model-notes.local.toml`: it takes that model's job
results, its own files and the speed figures given, and the profile says the results are
inherited.

The results are small samples from one machine: read the counts, the dates and the
`unsettled` verdicts before relying on a model. Switching evicts the loaded model, and
loading takes 13 to 200 seconds, so avoid flipping between models per request.

### Choosing what to use for a capability

`/v1/models/recommend` covers text models. For everything else (pictures, video, speech, music,
sound and 3D models) the
test harness writes a second file from curated notes, `capability-profiles.json`. Each
capability lists its models best first, with what the ranking rests on:

```toml
[profiles]
capabilities_file = "capability-profiles.json"   # read on every request
```

`GET /v1/capabilities` lists the capabilities this server can serve **now**: a model that
is not in `[[media.models]]` is left out, and a capability with no model set up appears
under `unavailable`. Each capability carries at most the **top 3**. `GET /v1/recommend`
asks about one:

```text
GET /v1/recommend?capability=image.edit&licence=commercial,conditional&prefer=speed&limit=2
```

| Parameter | Meaning |
|---|---|
| `capability` | A name from the file: `image.generate`, `image.edit`, `image.text`, `image.upscale`, `image.reflection-removal`, `image.segment`, `image.similarity`, `video.generate`, `video.upscale`, `speech.read-aloud`, `audio.music`, `audio.stems`, `audio.notes`, `audio.sound-effect` and `mesh.generate`. An unknown name gets 400 with the list. |
| `licence` | Keep only these categories, comma separated (see below). Without it nothing is hidden: the app decides. |
| `prefer` | `quality` (the order of the file, the default) or `speed` (shortest measured time first; models with no time last). |
| `limit` | 1 to 3. |

```json
{
  "configured": true,
  "capability": "image.edit",
  "ranked": [
    {"position": 1, "rank": 2, "model": "flux2-klein-4b", "licence": "commercial", "seconds": 5.0,
     "basis": "blind edit rounds 1 and 2, nine edits", "strengths": ["fastest"], "caveats": ["..."]}
  ],
  "excluded": [{"model": "qwen-image-2.1-turbo", "reason": "licence research-personal is not in commercial, conditional"}]
}
```

`position` is the place in this answer; `rank` is the place in the file, whatever order was
asked for. A model that is not set up is listed in `excluded` with the reason. Licence
categories: `commercial`; `conditional` (commercial with a condition such as a revenue cap);
`research-personal` (not for commercial use); `unknown`. Inferix never hides a model over its
licence; an app filters. Without the file the routes answer `{"configured": false}`.

To change a ranking, edit `scripts/eval/capability-notes.toml` after a blind round and run
`capabilities export` (see [docs/testing.md](docs/testing.md)); the same command rewrites
[docs/what-to-use.md](docs/what-to-use.md), the human version of this data. The model names
in the notes must be the names in `[[media.models]]`. Rankings rest on one person's blind
picks, a few prompts per kind and one picture each: every entry states its basis.

---

## Image Generation

`POST /v1/images/generations` serves images through
[stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp)'s `sd-server`.
It is off until `[media]` names the program and at least one model; see
`config.example.toml`.

```json
{ "model": "flux2-klein-4b", "prompt": "a hand-painted bar sign", "size": "1024x1024", "seed": 42 }
```

The reply holds `data[].b64_json` (PNG) with each image's `seed`, `width` and `height`.
`model` may be left out to use the first one configured. `steps` and `n` (1 to 8) are
also read. `guidance_scale` and `negative_prompt` are passed on only to a model with
`accepts_guidance = true`; otherwise the reply lists them in `ignored`, because distilled
models are spoiled by them.

The pictures carry no prompt, settings or file paths: `sd-server` is started with
`--disable-image-metadata`, and Inferix also removes any text or EXIF chunks from each PNG before
it replies. Video made with `sd-server` is covered by the same flag.

**The language model is unloaded while an image model is on the GPU.** An image job
waits for the chat reply in progress, then swaps. Chat requests get 503 with
`Retry-After` until no image job has run for `quiet_period_secs` (60); the next one then
starts the language model again. Expect the first image to take a few minutes when the
model files are not yet in memory, and give the client a long time limit. If the first
job on a newly loaded model fails, the language model is started again straight away.

### Picture sizes

By default every image model takes any `size` from 64x64 to 2048x2048. A model that cannot do
that can say so, and an app reads it from `/v1/media/models` to grey out the sizes it cannot
offer:

```toml
[[media.models]]
name = "klein"
args = ["--diffusion-model", "..."]

[media.models.sizes]
min_side   = 256                           # default 64
max_side   = 1536                          # default 2048
step       = 16                            # sides must be a multiple of this
max_pixels = 1048576                       # width times height
presets    = ["1024x1024", "768x1344"]     # sizes to offer in a menu
```

Everything is optional. The limits are enforced on `/v1/images/generations` and
`/v1/images/edits` (a size outside them gets 400 naming the model and the rule); `presets` only
suggests. A preset that the limits would refuse, or limits that contradict each other, stop the
server at startup.

### Choosing an image model

[docs/what-to-use.md](docs/what-to-use.md) ranks the models we tested for generation,
editing and exact-word text, with times and licences. Short version, on a 16 GB card with
48 GB of total video memory and weights streamed from RAM:

- **Fast and commercial:** Flux 2 Klein 4B (Apache-2.0), 3 to 5 s a picture and an edit.
- **Best exact words in pictures, commercial:** Qwen-Image 2512 (Apache-2.0), 90 to 120 s.
- **Fast and best overall, personal use only:** Qwen-Image 2.1 Turbo (Qwen Research License:
  research and personal use), 8 s a picture and 11 s an edit.
- **Sharper pictures from the two FLUX.2-latent models:** swap the VAE for MOSSFET
  (`--vae mossfet_v2_pruned.safetensors` in the model's `args`). It was sharper in 9 of 12
  blind pairs and costs no time; it does not work with Qwen-Image.
- **Editing with Qwen-Image 2.1:** add `--llm_vision` (the Qwen3-VL projector) to the model's
  `args`; a model without it takes no reference picture. The Turbo model also needs
  `--sigmas qwen-image-2.1-turbo`.

A sprite sheet in one picture failed on every model tested; generate frames and assemble
them, or use a pixel-art LoRA per frame.

### Editing

`POST /v1/images/edits` takes a multipart form: `image` (PNG, JPEG or WebP; up to four,
also as `image[]`) and `prompt`, which says what to change. `model`, `size`, `n`, `steps`
and `seed` work as above. Without `size` the result keeps the shape of the first picture,
at no more than about a megapixel. A photo tagged as sideways (as phones store them) is
turned upright first, and `rotate` (90, 180 or 270, clockwise) turns the first picture
further. `mask` is not supported.

The pictures are used as references. `strength` (0.1 to 1) also makes the edit start from
the first picture, so a lower value stays closer to it. It is coarse and differs by model:
FLUX.2 klein shows part of an edit at 0.6 and most of it at 0.9, Ideogram little below 0.9.
Leave it out for the full edit. With
`strength` the first picture is cropped to the shape of `size`, so leave `size` out, or ask
for the same shape, to keep the whole picture.

```bash
curl http://127.0.0.1:7432/v1/images/edits \
  -F model=ideogram-4.6-dev -F image=@sign.png -F "prompt=paint the sign blue"
```

## Tileable textures

![Grass, lava and a stone wall, each repeated three times across and down](docs/images/tileable-textures.jpg)

`"tileable": true` on `/v1/images/generations` makes a picture that repeats without seams, for
ground, walls and materials:

```bash
curl http://127.0.0.1:7432/v1/images/generations -H "Content-Type: application/json" \
  -d '{"prompt": "top-down texture of grass with small stones, even lighting", "size": "512x512", "tileable": true}'
```

- The picture is generated, its lighting is evened out, and each seam is inpainted. It takes
  four passes of the model instead of one.
- One picture at a time (`n` of 1), opaque, with sides from 256 in steps of 16.
- Describe the surface and ask for even lighting. Shadows and a single large object repeat badly.

## Transparent pictures

![A generated knight on grey, and the same knight cut out](docs/images/background-removal.jpg)

With background removal set up, Inferix makes sprites, icons and portraits with a real alpha
channel. It runs on the CPU (about 5 seconds a picture on a desktop processor), so the loaded
models stay where they are.

```bash
# cut the subject out of a picture you have
curl http://127.0.0.1:7432/v1/images/background-removal -F image=@knight.png
# or generate a sprite that is cut out already
curl http://127.0.0.1:7432/v1/images/generations -H "Content-Type: application/json" \
  -d '{"prompt": "a potion bottle, game icon, plain light grey background", "background": "transparent"}'
```

- `POST /v1/images/background-removal` takes one `image` (PNG, JPEG or WebP, multipart) and
  answers like the image endpoints, with a transparent PNG in `data[0].b64_json`.
- `/v1/images/generations` and `/v1/images/edits` take `background`: `transparent`, `opaque`
  or `auto` (the default). `auto` leaves a generation opaque, and keeps an edit transparent
  if the picture being edited was.
- The image models read and make opaque pictures only. A transparent picture is shown to the
  model on plain grey, and a transparent result is cut out of the model's picture afterwards,
  so the outline of an edited sprite follows the edit.
- A light or dark detail inside the subject (spots, eyes) is kept even if the model cuts it
  out. A real gap, such as the inside of a ring, stays open.
- Ask for a plain background in the prompt. A drawn shadow under the subject is sometimes
  taken for part of it; "no shadow" helps.

### Setup

1. A Python environment with three packages: `pip install onnxruntime numpy pillow`.
2. BiRefNet-lite (MIT) in ONNX format, 224 MB: `onnx/model.onnx` from
   [onnx-community/BiRefNet_lite-ONNX](https://huggingface.co/onnx-community/BiRefNet_lite-ONNX).
3. In `config.toml`:

```toml
[media.background]
python = "C:/tools/bg-venv/Scripts/python.exe"
model  = "C:/models/birefnet-lite/model.onnx"
# script = "scripts/media/cutout.py"   # the default, relative to where Inferix runs
# timeout_secs = 120
```

## Style LoRAs

![A knight without a LoRA, with the comic style and with the pixel-art style](docs/images/style-loras.jpg)

A LoRA holds one art style across many pictures. List the ones to offer, and a request asks
for one by name:

```bash
curl http://127.0.0.1:7432/v1/images/generations -H "Content-Type: application/json" \
  -d '{"prompt": "a knight in a castle doorway", "lora": {"name": "comic"}}'
```

- `strength` in `lora` is from above 0 to 2, and 1 by default. Most LoRAs distort well before 2.
- `/v1/images/edits` takes the form fields `lora` and `lora_strength`. The picture being edited
  has a strong say in the style of the result.
- A LoRA's trigger words, if it has any, still go in the prompt.
- `/v1/media/models` lists each image model's `loras`.

```toml
[media.lora]
dir = "path/to/loras"

[[media.lora.styles]]
name     = "comic"
file     = "comic-illustration-converted.safetensors"
models   = ["flux2-klein-4b"]   # the models it was trained for
strength = 1.0                  # what a request's strength of 1 means
```

Convert a downloaded LoRA first. Most are published with diffusers' layer names, of which
`sd-server` applies about a third without saying so; Inferix refuses such a file.

```bash
python scripts/media/convert_lora.py downloaded.safetensors converted.safetensors
```

That script is for FLUX.2 LoRAs. A Qwen-Image LoRA (such as the Lightning step-distilled ones)
needs only its tensor names prefixed with `diffusion_model.`, a change to the file's header;
without it Inferix refuses the file with HTTP 400. A step-distilled LoRA is used with its
own model entry (`--cfg-scale 1` and 4 or 8 `--steps`).

## Upscaling

`POST /v1/images/upscale` returns a picture at two or four times its size, sharpened by
Real-ESRGAN. Generate small and fast, ship at full size:

```bash
curl http://127.0.0.1:7432/v1/images/upscale -F image=@knight.png -F scale=4 -F device=gpu
```

- `scale` is 2 or 4 (the default). The picture may be up to about 1536x1536.
- `device` is `cpu` (the default) or `gpu`. On the CPU the chat model stays loaded and a 768
  pixel picture takes about a minute; on the GPU it takes seconds, and chat waits as it does
  for an image job.
- `model` is `upscaler` (Real-ESRGAN, the default) or [`kandinsky-imagesr`](#kandinsky-imagesr).
- Transparency is kept.

It needs `sd-cli` from the same stable-diffusion.cpp release and a 4x ESRGAN model, for example
[RealESRGAN_x4plus_anime_6B.pth](https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.2.4/RealESRGAN_x4plus_anime_6B.pth)
(BSD-3-Clause, 18 MB):

```toml
[media.upscale]
sd_cli_path = "path/to/sd-cli"
model       = "path/to/RealESRGAN_x4plus_anime_6B.pth"
```

### Kandinsky ImageSR

Real-ESRGAN, the anime model above, smears fur and brick on photographs into painted shapes.
`-F model=kandinsky-imagesr` uses [Kandinsky ImageSR 2.0](https://huggingface.co/kandinskylab/Kandinsky-ImageSR-2.0)
(MIT) instead, which draws real whiskers, fur and brickwork:

![A cat's chin at 4x: a plain resize, Real-ESRGAN and Kandinsky ImageSR side by side](docs/images/upscale-kandinsky.jpg)

Left to right: a plain resize of a 512 pixel picture, Real-ESRGAN, Kandinsky ImageSR.

```bash
curl http://127.0.0.1:7432/v1/images/upscale -F image=@photo.png -F model=kandinsky-imagesr -F scale=4 -F creativity=4
```

- It runs on the GPU only, as a job that holds it like an image job; chat waits. Each picture
  starts the program afresh, which loads 8 GB of weights: a 512 pixel picture at 4x (2048
  pixels) takes about 30 seconds on a 16 GB RTX 4070 Ti Super, and about a minute when the chat
  model has to be unloaded first.
  A 1024 pixel picture at 4x (4096 pixels, an 18 MB PNG) takes about a minute, and the card
  shows 15 GB in use.
- `scale` is 2 or 4, and the picture may be up to about 1024x1024.
- `creativity` is 0 to 8 (default 4). Lower keeps fine text and detail as it was; higher
  invents more. Only for this model.
- Transparency is kept.

It is a PyTorch program, set up once (the weights are 8 GB; each file's SHA-256 is below):

```bash
git clone https://github.com/kandinskylab/kandinsky-image-sr.git kandinsky-sr
git -C kandinsky-sr checkout b5dafdcd81e578ac5549dd6a79b641987a8eaf03   # what this was tested with
python -m venv kandinsky-venv
kandinsky-venv/bin/pip install torch torchvision --index-url https://download.pytorch.org/whl/cu128
kandinsky-venv/bin/pip install ./kandinsky-sr                     # Windows: kandinsky-venv\Scripts\pip
```

Weights, from `kandinskylab/Kandinsky-ImageSR-2.0` at `44f95143faaac940723baba66e82ad01e8f0cba7`,
into a folder that keeps their layout (`model_index.json`, `transformer/`, `vae/`, and the
`config.json` beside each file):

| File | Size | SHA-256 |
|---|---|---|
| `transformer/diffusion_pytorch_model.safetensors` | 7.9 GB | `ec04f8d456b197bb0281d0ea7bb263f096d4ba3899233fa5c2ff8aceea8796af` |
| `vae/diffusion_pytorch_model.safetensors` | 168 MB | `f5b59a26851551b67ae1fe58d32e76486e1e812def4696a4bea97f16604d40a3` |

```toml
[media.upscale.kandinsky]
python    = "/path/to/kandinsky-venv/bin/python"
code_dir  = "/path/to/kandinsky-sr"
model_dir = "/path/to/imagesr-bf16"
# timeout_secs = 600
```

It also needs an image model to be set up, as it takes the GPU the way an image job does.

#### Kandinsky ImageSR Flash

`-F model=kandinsky-imagesr-flash` runs the same program with
[ImageSR 2.0 Flash](https://huggingface.co/kandinskylab/Kandinsky-ImageSR-2.0-Flash) (MIT), with
weights about half the size. It takes the same settings. In our tests it needed about 40% less GPU
memory and looked very close. The model itself ran about twice as fast, but a whole request was
barely faster, because the program is started for each picture.

Download it from revision `18fa6a871d88c80bc02c92cfe36e8d8eaf98bff6` into a folder of its own, laid
out like the one above, and name it:

```toml
[media.upscale.kandinsky]
flash_model_dir = "path/to/imagesr-flash"    # beside python and code_dir
```

| File | SHA-256 |
|---|---|
| `transformer/diffusion_pytorch_model.safetensors` | `c58b7ff67398e69290cf7a99c0eb0b2955d84a8af682067e45e2045579739b06` |
| `vae/diffusion_pytorch_model.safetensors` | `f5b59a26851551b67ae1fe58d32e76486e1e812def4696a4bea97f16604d40a3` |

### WinkyUpscaler

`-F model=winky-fast` or `winky-detailed` uses [WinkyUpscaler 2](https://github.com/zyromay/WinkyUpscaler-2)
(Apache-2.0), two small networks that run on the processor, so the loaded chat model stays where
it is.

```bash
curl http://127.0.0.1:7432/v1/images/upscale -F image=@photo.png -F model=winky-fast -F scale=4
```

- A 512 pixel picture at 4x takes about 3 seconds (`winky-fast`) or 6 seconds (`winky-detailed`),
  including starting the program, on a desktop processor; a 1536 pixel picture at 4x took about
  13 seconds with `winky-fast`.
- It runs on the CPU only. `scale` is 2 or 4 (2x is the 4x picture made smaller), and the picture
  may be up to about 1536x1536. Transparency is kept.
- In our few tests on generated pictures it was softer than Kandinsky and kept more texture than
  the anime model above. Photographs and flat artwork were not compared.

Set up once. The CPU build of PyTorch is enough:

```bash
git clone https://github.com/zyromay/WinkyUpscaler-2.git winky
git -C winky checkout 8bde208a7184d18a4b571cb0e17b61f518d57535    # what this was tested with
python -m venv winky-venv
winky-venv/bin/pip install torch --index-url https://download.pytorch.org/whl/cpu
winky-venv/bin/pip install safetensors numpy pillow                 # Windows: winky-venv\Scripts\pip
```

```toml
[media.upscale.winky]
python   = "path/to/winky-venv/bin/python"
code_dir = "path/to/winky"
```

The weights come with the checkout, in `weights/`:

| File | SHA-256 |
|---|---|
| `WinkyUpscaler2-Detailed_x4.safetensors` | `fca51d75519d6b6650bdc26cc549805d29e6c6a1a63ad9909a53a052c814b231` |
| `WinkyUpscaler2-Fast_x4.safetensors` | `880dd0468dc697d01b96ba21b0956f4e19c5cf4b700640b698bdfc35bb89689f` |

## Reflection removal

`POST /v1/images/reflection-removal` takes the reflections out of a photograph taken through
glass, such as a shop window, and keeps what is behind it. It uses
[WindowSeat](https://github.com/huawei-bayerlab/windowseat-reflection-removal), a LoRA on
Qwen-Image-Edit-2509 (all Apache-2.0):

```bash
curl http://127.0.0.1:7432/v1/images/reflection-removal -F image=@window.jpg
```

- The only field is `image`: an opaque PNG, JPEG or WebP, up to about 4096x4096. A picture with
  transparency is refused. The answer has the size of the picture.
- It takes the GPU as an image job does, and chat waits. A 1024 pixel photograph takes about 50
  seconds on a 16 GB RTX 4070 Ti Super, most of it loading the model; the card shows 5 to 12 GB
  in use and 60 GB of system memory stayed free.
- The transformer is a 12 GB quantised file whose blocks wait in system memory and are moved to
  the card two at a time, which is what keeps the GPU's share small. Without that, the same run
  took 150 seconds a tile on a shared 16 GB card.

It is a PyTorch program, set up once:

```bash
git clone https://github.com/huawei-bayerlab/windowseat-reflection-removal.git windowseat
git -C windowseat checkout e5ccbebd583ba53f385092ff5cb02898f1645709   # what this was tested with
python -m venv windowseat-venv
windowseat-venv/bin/pip install torch torchvision --index-url https://download.pytorch.org/whl/cu128
windowseat-venv/bin/pip install diffusers peft transformers accelerate gguf safetensors imageio pillow numpy tqdm
```

(Versions it was tested with: torch 2.11, diffusers 0.43, peft 0.22, transformers 5.27.)

Weights, into one folder with this layout (check each with `sha256sum`):

| File | Where | SHA-256 |
|---|---|---|
| `Qwen-Image-Edit-2509-Q4_K_S.gguf` (12.2 GB) | `QuantStack/Qwen-Image-Edit-2509-GGUF` at `84a3006979126011422eeeefe0c9485ddf431ef5` | `07e64364812e527e0e39db3770440f76a5ed4732926c54a0a0e7da841cbe0ce6` |
| `transformer/config.json` | `Qwen/Qwen-Image-Edit-2509` at `d3968ef930e841f4c73640fb8afa3b306a78167e` | `247c94f9b923a7d6b6035ca76d27b556bd0efd1a8c7672f31f037644fcce340e` |
| `vae/config.json` | the same | `c448160dba5ce79c965cb075ee02e18d1c42eb6424f787e5869790d577b56a65` |
| `vae/diffusion_pytorch_model.safetensors` (254 MB) | the same | `0c8bc8b758c649abef9ea407b95408389a3b2f610d0d10fcb054fe171d0a8344` |
| `lora/model_index.json` | `huawei-bayerlab/windowseat-reflection-removal-v1-0` at `c1f59ca02bff68535c976e5e17147b3d9323309e` | `17077a40667717b7eca7d88f7c6bd80d6203429d8c01b87d8304ced036d0592b` |
| `lora/text_embeddings/state_dict.safetensors` | the same | `7c1ed19a8482752529c3e468d4f5eb933481bea8c00d7a69c8d51dfb2fdd091b` |
| `lora/transformer_lora/adapter_config.json` | the same | `2d1a6773164943ceb283698321414479e98a696d2911e0058bb9a74f3faca47b` |
| `lora/transformer_lora/pytorch_lora_weights.safetensors` (1.7 GB) | the same | `2f04225c5be1cac69a5d76faf4c95515d5503210cfee73c0bb1e79309f5a74e9` |

```toml
[media.reflection]
python    = "/path/to/windowseat-venv/bin/python"
code_dir  = "/path/to/windowseat"
model_dir = "/path/to/windowseat-weights"
# gguf         = "Qwen-Image-Edit-2509-Q4_K_S.gguf"
# script       = "scripts/media/reflection.py"
# timeout_secs = 900
```

It also needs an image model to be set up, as it takes the GPU the way an image job does.

## Editing part of a picture

`/v1/images/edits` takes a `mask`, to change one area and leave the rest alone:

```bash
curl http://127.0.0.1:7432/v1/images/edits \
  -F image=@knight.png -F mask=@helmet-mask.png \
  -F "prompt=a golden crown on the knight's helmet"
```

- The mask works as in the OpenAI API: a PNG the size of the picture, **transparent where the
  picture should change** and opaque where it should not. Half-transparent pixels blend.
- The result has the size of the picture (so `size` is refused), and **every pixel outside
  the mask is exactly as it was sent**: Inferix pastes the model's work into the original.
- Describe what should be in the area. `strength` (0.1 to 1, default 1) holds the result
  closer to what was there when lowered.
- Leave some room around the thing to change; the model draws to fit the mask.
- A transparent sprite stays as it was outside the mask, alpha included.

## Selecting things in a picture

`POST /v1/images/segment` says which pixels belong to something: by name, by a box around it, or
by clicking on it. The answer is a mask, ready for the `mask` of
[masked edits](#editing-part-of-a-picture), so "put a crown on the knight's helmet" needs no
hand-drawn mask. It uses [SAM 3](https://github.com/facebookresearch/sam3) and only makes masks,
never pixels.

```bash
# every helmet in the picture, as an edit mask (transparent where the helmets are, grown by 8 px)
curl http://127.0.0.1:7432/v1/images/segment -F image=@knight.png -F "name=helmet" -o helmet-mask.png

# the object inside a box, or at a click
curl http://127.0.0.1:7432/v1/images/segment -F image=@knight.png -F "box=120,40,260,190" -o mask.png
curl http://127.0.0.1:7432/v1/images/segment -F image=@knight.png -F "point=200,110" -o mask.png
```

| Field | Default | Description |
|---|---|---|
| `image` | required | The picture, up to 8192 pixels on a side. The mask matches its pixels as stored: turn a phone photo upright first |
| `name` | | A few words for what to select: every instance above the score threshold is returned |
| `box` | | `x0,y0,x1,y1` in pixels: the one object inside it |
| `point` | | `x,y` in pixels, or `x,y,0` for a click that is *not* on the object. Repeat it for several clicks (at most 16, at least one on the object) |
| `output` | `edit-mask` | `edit-mask`: a PNG transparent where the object is, for `/v1/images/edits`. `matte`: a grey PNG, white where the object is. `json`: every candidate with its score, box, area and matte |
| `grow` | `8` for `edit-mask`, else `0` | Pixels to grow the mask by (0 to 64), as a disc: an edit needs room around the object |
| `mode` | | `subject`: the main subject of the picture, with nothing to describe. `background`: everything else. Answered by the [background removal](#transparent-pictures) model on the CPU, so it needs no GPU and no `[media.segment]` |
| `candidate` | best | 0 to 2: use that candidate instead of the best (see below). Not with `mode` |

Send exactly one of `name`, `box`, `point` or `mode`. For a name the mask is the **union of all
instances**, or one instance if `candidate` says which. A click or a box is ambiguous, so the
worker gives three candidates from the part to the whole; a click on a dog's harness strap selects
the strap first. By default the best-scoring one is used; ask for `output=json` to see all three
(with their scores) and send the one you want as `candidate`.

The reply is the PNG, with `X-Model`, `X-License` and `X-Instances` headers; `json` adds the
model, its `license` and `commercial_use`. A name that is not found is a 422 saying so (in `json`
the candidate list is simply empty). It is 404 until `[media.segment]` is set up (`mode` needs `[media.background]` instead, and then `X-Model` is `birefnet-lite` and `X-License` is `MIT`). A `mode` mask is the model's soft edge cut at half, so it is as sharp as the other masks; `grow` and `output` work the same.

**The worker keeps SAM 3 loaded.** It takes the GPU like an image job, loading the model once
(a minute on the first read of the weights, a few seconds afterwards), and answers each later
request in about a fifth of a second until chat needs the GPU back after the quiet period. A run
of requests pays the load once. It needs about 3 GiB of video memory for names and 2 GiB more
once the first click or box has loaded the second model.

SAM 3 is under the Meta SAM License: commercial use is allowed, there is no revenue limit, and
use for military, weapons, nuclear, espionage and other prohibited ends is not. Anyone you give
the weights to gets the licence text. See [docs/model-registry.md](docs/model-registry.md).

### Setup

A Python environment with `torch`, `transformers` (a version with SAM 3) and `pillow`, and the
SAM 3 weights folder (3.4 GB):

```toml
[media.segment]
python  = "/path/to/venv/bin/python"
weights = "/path/to/sam3"
# worker               = "scripts/media/segment_worker.py"
# internal_port        = 7436
# startup_timeout_secs = 600
```

## Picture similarity

![A knight compared with an edited version of itself, a pixel-art knight, a mage and a potion, each with its similarity](docs/images/similarity.jpg)

`POST /v1/images/similarity` says how much pictures look like a reference picture, with
[DINOv3](https://github.com/facebookresearch/dinov3). It runs on the CPU in about a second, so
chat stays up and nothing waits for the GPU.

```bash
curl http://127.0.0.1:7432/v1/images/similarity \
  -F image=@knight.png -F candidate=@edit1.png -F candidate=@edit2.png
```

```json
{"model": "dinov3-vits16", "data": [{"index": 0, "similarity": 0.88},
                                    {"index": 1, "similarity": 0.43}]}
```

Send one `image` and 1 to 32 of `candidate`, each a PNG, JPEG or WebP, 64 MB in all. Scores come
back in the order the candidates were sent. They run from -1 to 1; what counts as close enough
is for the caller to decide. As a guide, measured on game art:

| Compared with a picture of a knight, or of a chest | Similarity |
|---|---|
| The same knight with its background removed | 0.99 |
| The same knight, partly repainted | 0.84 to 0.88 |
| The chest's 3D model, seen from three-quarters | 0.78 |
| A pixel-art knight | 0.61 |
| The chest's 3D model, seen from the front or the back | 0.58 |
| A realistic knight | 0.43 |
| An armchair, against the chest | 0.32 |
| A mage, against the knight | 0.21 |
| A potion bottle, against the knight | 0.11 |

It compares what is in the pictures more than how they are drawn, so it is not a measure of art
style, and it cannot search by text.

### Setup

In a Python environment with `onnxruntime`, `numpy` and `pillow` (the one for background
removal will do), and with `model.onnx` and `model.onnx_data` from the `onnx` folder of
[onnx-community/dinov3-vits16-pretrain-lvd1689m-ONNX](https://huggingface.co/onnx-community/dinov3-vits16-pretrain-lvd1689m-ONNX)
together in one folder (86 MB). DINOv3 has
[its own licence](https://ai.meta.com/resources/models-and-libraries/dinov3-license/).

```toml
[media.similarity]
python = "path/to/venv/python"
model  = "path/to/dinov3-vits16/model.onnx"
# script = "scripts/media/similarity.py"   # the default, relative to where Inferix runs
```

## 3D models

![A treasure chest modelled from a picture, and an armchair modelled from a one-line prompt](docs/images/3d-models.jpg)

`POST /v1/3d/generations` makes a textured `.glb` of an object, from a picture of it or from a
prompt. There are two models:

| `model` | Time on a 16 GB card | Good for |
|---|---|---|
| `trellis2` (default) | about 3 minutes | The model you keep. [TRELLIS.2](https://github.com/microsoft/TRELLIS.2) through [trellis.cpp](https://github.com/pwilkin/trellis.cpp); needs about 7 GB of VRAM |
| `triposr` | about 20 seconds | A quick draft. [TripoSR](https://github.com/VAST-AI-Research/TripoSR); shapes are lumpier and often lean |

Both suit props: chests, barrels, furniture, rocks, plants. The back is guessed, and neither is
the tool for characters that need rigging. With only one of the two set up, that one is the
default.

A model takes a while, so the request starts a **job** and the client comes back for the result:

```bash
# 1. start a job (202), from a picture...
curl http://127.0.0.1:7432/v1/3d/generations -F image=@chest.png
#    ...or from a prompt: the image model draws the object first
curl http://127.0.0.1:7432/v1/3d/generations -F "prompt=a chunky wooden armchair with a red cushion"
# 2. follow it: status is queued, running, completed, failed or cancelled
curl http://127.0.0.1:7432/v1/3d/jobs/mesh_...
# 3. fetch the model once it is completed
curl -o chest.glb http://127.0.0.1:7432/v1/3d/jobs/mesh_.../content
# or stop it
curl -X POST http://127.0.0.1:7432/v1/3d/jobs/mesh_.../cancel
```

The request is a multipart form with one of `image` and `prompt`, and any of the rest:

| Field | Default | |
|---|---|---|
| `image` | | PNG, JPEG or WebP. Transparent around the object, or background removal is run first |
| `prompt` | | What to make. Needs background removal to be set up |
| `model` | `trellis2` | or `triposr` |
| `seed` | random | seeds the picture drawn from a prompt, and TRELLIS.2 |
| `attempts` | 2, or 1 with a `seed` | TRELLIS.2, 1 to 3: how many models to make at most in search of one that matches the picture (see [Checking the result](#checking-the-result)) |
| `triangles` | 15000 | 1000 to 300000 for TRELLIS.2, 500 to 200000 for TripoSR. A target: the result is close to it |
| `texture` | 1024 | side of the baked texture: 512, 1024 or 2048. TripoSR also takes 0, which colours the vertices instead |
| `height` | 1.0 | height of the model in metres |
| `resolution` | 256 | TripoSR only, 128 to 512: the grid the surface is found on |
| `threshold` | 25 | TripoSR only, 1 to 100: lower fills thin parts out, higher trims them |

- The model is Y-up and stands on the ground at the origin, so Godot can import it as it is.
- Use a picture of the whole object, lit evenly, seen from about eye level.
- One model is made at a time, and it takes the GPU like an image job, so chat waits for it.
- Jobs are kept in memory: the last three models stay available, and a restart forgets them.

### Checking the result

![A picture of a ghost; a first 3D model of it, stuck inside a box, scored 0.68; and a second one with a new seed, scored 0.81](docs/images/3d-check.jpg)

Now and then a model comes out wrong. Where [picture similarity](#picture-similarity) is set
up, Inferix renders each finished model from 36 angles on the CPU and scores the best view
against the picture, in about 5 seconds. A TRELLIS.2 model that scores under 0.72 is made again
with a new seed, and the better of the two is the one you get. A completed job says what
happened:

```json
{"status": "completed", "match": 0.81, "attempts": 2, "seed": 42, "model_seed": 1830211, "...": "..."}
```

- `match` is the kept model's score, or `null` if it was not checked. A check that fails
  never fails the job.
- `model_seed` is the seed that made the kept model. After a retry it differs from `seed`.
- A request with a `seed` is tried once, unless it also asks for `attempts`.
- TripoSR models are scored but not retried: it would make the same model again.
- The check catches a model of the wrong shape, not one that is merely a bit lumpy. The
  default mark of 0.72 comes from a small sample with one real failure, so adjust it to
  your own assets:

```toml
[media.mesh.check]
# attempts     = 2
# min_match    = 0.72
# script       = "scripts/media/check_3d.py"
# timeout_secs = 180
```

### Setup

3D needs image generation to be set up, and for prompts and for pictures without
transparency, [background removal](#transparent-pictures). Each model is set up on its own.

**TRELLIS.2** needs `trellis-cli` from trellis.cpp 0.9.1 or later (0.8.1 has no triangle
target) and about 10 GB of weights. Take a release build if there is one for your platform,
or build it:

```bash
git clone --recursive https://github.com/pwilkin/trellis.cpp.git
git -C trellis.cpp checkout 6b9d57fb   # the commit tested
git -C trellis.cpp submodule update --init --recursive
# on Windows, add -DGGML_OPENMP=OFF
cmake -S trellis.cpp -B trellis.cpp/build -G Ninja -DCMAKE_BUILD_TYPE=Release -DGGML_CUDA=ON
cmake --build trellis.cpp/build --target trellis-cli
```

From the `q8` folder of [ilintar/trellis2-gguf](https://huggingface.co/ilintar/trellis2-gguf),
put these in one folder: `dinov3`, `birefnet`, `ss_flow`, `ss_dec`, `shape_flow_512`,
`shape_flow_1024`, `shape_dec`, `tex_flow_512`, `tex_flow_1024` and `tex_dec` (all `.gguf`).
TRELLIS.2 is MIT-licensed; its image encoder, DINOv3, has
[its own licence](https://ai.meta.com/resources/models-and-libraries/dinov3-license/).

```toml
[media.mesh.trellis]
cli       = "full/path/to/trellis-cli"
model_dir = "full/path/to/trellis2-weights"
# resolution   = 512   # the default; 1024 takes far longer and more memory
# timeout_secs = 900
```

**TripoSR** runs in a Python 3.10+ environment with a CUDA build of torch:

```bash
git clone https://github.com/VAST-AI-Research/TripoSR.git
git -C TripoSR checkout 107cefdc244c39106fa830359024f6a2f1c78871   # the commit tested
pip install "transformers==4.35.0" "huggingface-hub<0.26" omegaconf einops trimesh PyMCubes \
  xatlas moderngl fast-simplification scipy Pillow
```

Put three files in a folder: `model.ckpt` and `config.yaml` from
[stabilityai/TripoSR](https://huggingface.co/stabilityai/TripoSR), and `config.json` from
[facebook/dino-vitb16](https://huggingface.co/facebook/dino-vitb16) renamed to
`dino-config.json`. TripoSR's own compiled dependencies are not needed.

```toml
[media.mesh]
python    = "path/to/venv/python"
code_dir  = "path/to/TripoSR"
model_dir = "path/to/triposr-model"
# script  = "scripts/media/image_to_3d.py"   # the default, relative to where Inferix runs
```

## Video

`POST /v1/video/generations` makes a short clip (image-to-video, or from a prompt alone)
through the same `sd-server` as images: silent with LTX-2.5, or with stereo sound with
[MiniMax H3](#minimax-h3-video-with-sound). It is off until `[[media.models]]`
holds a model with `kind = "video"`. A clip takes minutes, so the request starts a **job**
and the client comes back for the result:

```bash
# 1. start a job (202)
curl http://127.0.0.1:7432/v1/video/generations -H "Content-Type: application/json" \
  -d '{"prompt": "slow camera push in, lantern light flickers", "image": "<base64 picture>"}'
# 2. follow it: status is queued, running, completed, failed or cancelled
curl http://127.0.0.1:7432/v1/video/jobs/vid_...
# 3. when it is completed, fetch the WebM
curl -o clip.webm http://127.0.0.1:7432/v1/video/jobs/vid_.../content
# stop a job that is waiting or running
curl -X POST http://127.0.0.1:7432/v1/video/jobs/vid_.../cancel
```

- Request fields: `prompt`, `model`, `image` (a base64 starting picture; leave it out for a
  clip from the prompt alone), `end_image` (a base64 picture the clip should finish on; it needs
  `image` too, so the clip runs from one picture to the other), `ref_images` (a list of
  base64 pictures of who or what should appear; see
  [Reference pictures](#reference-pictures-for-video)), `size` (`960x544`; sides in multiples of 32), `frames` (the
  counts depend on the model: 8k+1 for LTX, such as 25, 49, 97; 17k+5 for MiniMax H3, such
  as 56 or 124), `steps` (more is slower; see each model for what it takes), `seed` and `output_format` (`webm`, the default, or `ogv`; see
  [Ogg Theora for Godot](#ogg-theora-for-godot)). Frames per second and steps come from the
  model's limits.
- A job's reply has its `status`, a `progress` of stage and counts, and, once completed,
  a `content_url`. A failed job's `error` names the cause when it is one of: out of memory, a missing model
  file, a media tool crash or the time limit; otherwise it points at the server log. At most four jobs may
  wait or run (429 beyond that). Jobs are kept in memory: a restart forgets them, a finished
  one is forgotten after an hour, and only the newest three clips are kept (410 once removed).
- **The language model is unloaded while a video job runs**, as for images: chat gets 503
  with `Retry-After` until the quiet period after the last job. Allow for about two minutes
  for a 4-second clip, plus model loading the first time.
- The clips carry no prompt, settings or file paths (`--disable-image-metadata`), and
  nothing but the state, progress and the clip is taken from `sd-server`'s answer.
- A clip has sound only if the model makes it. LTX as set up below is silent; MiniMax H3
  gives stereo audio (Opus in the WebM, Vorbis in the `.ogv`).
- A job's reply names the clip's `format`, and `/content` answers with its type
  (`video/webm` or `video/ogg`) and a file name.

### Ogg Theora for Godot

Godot 4 plays only Ogg Theora (`.ogv`) in its built-in video player; it dropped WebM in 4.0.
`sd-server` cannot write `.ogv`, so Inferix converts: with `ffmpeg_path` set, a request with
`"output_format": "ogv"` gets the clip converted by `ffmpeg` (libtheora, Vorbis audio if the
clip has sound, no metadata) once `sd-server` is done and the GPU is free. A 4-second 960x544 clip takes about
3 seconds and comes out near 2.4 MB at `theora_quality = 7` (the WebM is about 22 MB);
quality 9 is about 4.8 MB. Theora is a second lossy encoding of the WebM, so expect a
small loss: on a test clip the SSIM against the WebM was 0.97 at quality 7 and 0.98 at 9.
Without `ffmpeg_path`, `ogv` is refused with a 400, and `/v1/media/models` lists only
`webm` under `output_formats`.

`ffmpeg` needs the `libtheora` encoder: the "essentials" Windows build from gyan.dev has it
(check with `ffmpeg -encoders`). Inferix does not ship it.

```toml
[media]
ffmpeg_path    = "C:/tools/ffmpeg/bin/ffmpeg.exe"
theora_quality = 7
```

### Setup

LTX-2.5 needs four files for `sd-server`: the distilled model (GGUF), the video VAE
(`ltx-2.5-video-vae-conv-bf16.safetensors`), and LTX's own Gemma 4 text encoder (stock Gemma 4
does not work). Ungated copies are in the `unsloth/LTX-2.5-GGUF` repository. The text encoder
file is large; converting it to `q8_0` with `sd-cli -M convert --type q8_0` halves it.

```toml
[[media.models]]
name = "ltx-2.5"
kind = "video"
args = ["--diffusion-model", "C:/models/ltx-2.5-22b-distilled-Q3_K_XL.gguf",
        "--vae", "C:/models/ltx-2.5-video-vae-conv-bf16.safetensors",
        "--llm", "C:/models/gemma4-12b-with-proj-ltx-2.5-Q8_0.gguf",
        "--backend", "cuda0", "--offload-to-cpu", "--cfg-scale", "1"]

[media.models.video]        # optional; these are the defaults
max_frames = 97
max_pixels = 522240         # 960 x 544
```

- **Name the GPU with `--backend cuda0`.** With both the CUDA and Vulkan backends in the
  `sd-server` folder it picks the card with the most free memory, which can be a slower one:
  on this setup an Intel card was about 13 times slower. Splitting a model across two cards
  was far slower still, so run video on one NVIDIA card.
- **Memory** (a 4-second 960x544 clip, `--offload-to-cpu`, one 16 GB card): the Q3 model
  peaked at about 15.2 GB of video memory and 29 GB of system RAM; the Q4 model (`UD-Q4_K_XL`,
  2 GB larger) at 15.6 GB and 31 GB, which leaves little room. The first job after loading
  the model took about 6 minutes, 4 of them loading; later ones about 2. A larger
  quantisation or a bigger clip needs lower limits; raise `max_frames` and `max_pixels` only
  after measuring, and lower them if a job runs out of memory.
- **Licence:** LTX-2.x is under the LTX-2.x Community License: free below USD 10 million of
  annual revenue, a paid licence above it, and a list of use restrictions. Read it before
  commercial use.

### MiniMax H3 (video with sound)

MiniMax H3 makes the picture and its stereo sound in one pass. It needs a `sd-server` build
with H3 support and four files: the diffusion model, the Qwen3-VL-32B text encoder made for
H3, the video VAE and the audio VAE. See
[stable-diffusion.cpp's guide](https://github.com/leejet/stable-diffusion.cpp/blob/master/docs/models/minimax_h3.md).

```toml
[media]
ffmpeg_path = "C:/tools/ffmpeg/bin/ffmpeg.exe"   # required: sd-server saves the sound with it

[[media.models]]
name = "minimax-h3"
kind = "video"
args = ["--diffusion-model", "C:/models/minimax_h3_fl2va_pruned-Q4_K.gguf",
        "--llm", "C:/models/qwen3vl_32b_minimax_h3-Q4_K_M.gguf",
        "--vae", "C:/models/minimax_h3_video_vae_fp16.safetensors",
        "--audio-vae", "C:/models/minimax_h3_audio_vae_fp32.safetensors",
        "--backend", "cuda0", "--offload-to-cpu", "--rng", "cpu", "--cfg-scale", "1"]

[media.models.video]
steps          = 20
frame_step     = 17      # a clip has 17k+5 frames
frame_offset   = 5
min_frames     = 22
default_frames = 124     # 5.2 s at 24 fps
max_frames     = 124
default_width  = 864
default_height = 480
max_pixels     = 414720  # 864 x 480
```

- Inferix puts the folder of `ffmpeg_path` first on `sd-server`'s `PATH`, and refuses to start
  if a video model has `--audio-vae` and `ffmpeg_path` is not set.
- `image_input = false` under `[media.models.video]` refuses starting pictures for a model, and
  `end_image_input = false` refuses end pictures.

#### Reference pictures for video

A character or prop can be shown to the model as pictures, so that it keeps its look in the
clip. This needs MiniMax H3's **Ref2VA** diffusion model
([GGUF](https://huggingface.co/leejet/MiniMax-H3-GGUF)) as a video model of its own; the
text encoder and VAEs are the same as for the other H3 model:

```toml
[[media.models]]
name = "minimax-h3-ref"
kind = "video"
args = ["--diffusion-model", "C:/models/minimax_h3_ref2va_pruned-Q4_K_M.gguf",
        "--llm", "C:/models/qwen3vl_32b_minimax_h3-Q4_K_M.gguf",
        "--vae", "C:/models/minimax_h3_video_vae_fp16.safetensors",
        "--audio-vae", "C:/models/minimax_h3_audio_vae_fp32.safetensors",
        "--backend", "cuda0", "--offload-to-cpu", "--rng", "cpu", "--cfg-scale", "1"]
[media.models.video]
steps = 20
frame_step = 17
frame_offset = 5
min_frames = 22
default_frames = 124
max_frames = 124
default_width = 864
default_height = 480
max_pixels = 414720
image_input = false
end_image_input = false
max_ref_images = 4
```

- Send `ref_images` and name them in the prompt as `<Picture 1>`, `<Picture 2>`, in the
  order sent: "the robot from `<Picture 1>` carries the lantern from `<Picture 2>`".
- `max_ref_images` is 0 (none taken) unless set. References cannot be combined with `image`
  or `end_image`.

#### Carrying on from a clip

A reference model (`max_ref_images` above 0) can also make what comes after an earlier clip.
It needs `ffmpeg_path`.

```bash
curl http://127.0.0.1:7432/v1/video/generations -H "Content-Type: application/json" \
  -d '{"model": "minimax-h3-ref", "continue_job": "vid_...",
       "prompt": "Continue <Video 1>: the robot stops by a lamp post and looks up."}'
```

- `continue_job` names a finished video job on this server; `continue_video` sends a WebM,
  Ogg or MP4 clip as base64 instead.
- `continue_frames` is how many of the clip's last frames the model is shown (with their
  sound): 56 unless set, and a count the model's frame rule allows.
- The reply is only the new part. Name the old clip `<Video 1>` in the prompt; `ref_images`
  can be sent as well.
- The new part follows the scene, characters and action, but it is **not frame-exact**: expect
  a small jump where the two meet. A short cross-fade hides it.
- A finished job is kept only for a while; keep the clip if you may continue it later.
- **Time and memory** on a 16 GB card with 128 GB of system RAM (Q4 files, about 34 GB): a
  5-second 864x480 clip took about 4.5 minutes and a 2-second 640x352 clip about 75 seconds,
  with a peak of 15.7 GB of video memory. The first clip also reads the files: about 2 extra
  minutes from a SATA SSD and much longer from a hard drive, so keep them on an SSD.
- **Licence:** MiniMax H3 has its own licence, which by default does not cover some countries
  and regions. Read it, and get what it requires, before you use the model.

### MiniMax H3, fast

[HyperFlow H3 Flash](https://huggingface.co/VideoRebirthAI/hyperflow-h3-flash) is a distilled
H3 that needs 4 to 8 steps instead of 20. It uses the same text encoder and VAEs, so it is one
more file (Q4_K_M, 9 GB) and one more model entry. It only works on the noise schedules it was
trained for, so the entry lists them, and a request may ask for those numbers of steps:

```toml
[[media.models]]
name = "minimax-h3-fast"
kind = "video"
args = ["--diffusion-model", "C:/models/minimax_h3_fl2va_hyperflow_flash_14b-Q4_K_M.gguf",
        "--llm", "C:/models/qwen3vl_32b_minimax_h3-Q4_K_M.gguf",
        "--vae", "C:/models/minimax_h3_video_vae_fp16.safetensors",
        "--audio-vae", "C:/models/minimax_h3_audio_vae_fp32.safetensors",
        "--backend", "cuda0", "--offload-to-cpu", "--rng", "cpu", "--cfg-scale", "1"]

[media.models.video]
steps          = 8
frame_step     = 17
frame_offset   = 5
min_frames     = 22
default_frames = 124
max_frames     = 124
default_width  = 864
default_height = 480
max_pixels     = 414720

[media.models.video.sigmas]
"4" = [1.0, 0.962575853, 0.755781889, 0.312497854, 0.0]
"6" = [1.0, 0.982655942, 0.914642572, 0.674755692, 0.385223746, 0.159055337, 0.0]
"8" = [1.0, 0.993909776, 0.9842875, 0.966063678, 0.923076928, 0.834942341, 0.696852028, 0.468753338, 0.0]
```

- A 5-second 864x480 clip on a 16 GB card: about 1 min 40 s at 8 steps, 1 min 25 s at 6 and
  1 min 5 s at 4, against 4 min 25 s for H3 at 20 steps. At 4 steps the framing suffers.
- The schedules are the values behind `sd-server`'s `hyperflow-h3-flash-*` presets: the grids
  published with the model, with its shift of 12 applied. The unshifted grids from the model
  card make clips too, but not the right ones.
- It is under the same licence as MiniMax H3.

## Video upscaling

`POST /v1/video/upscale` makes a clip sharper and larger with
[SeedVR2](https://github.com/ByteDance-Seed/SeedVR) (ByteDance Seed, Apache 2.0). Generate
small and fast, then ship it at full size: a 864x480 clip from MiniMax H3 or a 640x352 one
from LTX-2.5 comes out with real detail in faces, cloth and edges, not just more pixels. Like
a video it is a **job**, and the GPU is used the way it is for an image job:

```bash
# 1. send the clip (202)
curl http://127.0.0.1:7432/v1/video/upscale -F video=@clip.webm -F resolution=960
# 2. follow it: status is queued, running, completed, failed or cancelled
curl http://127.0.0.1:7432/v1/video/upscale/jobs/vup_...
# 3. when it is completed, fetch the clip
curl -o clip-960.webm http://127.0.0.1:7432/v1/video/upscale/jobs/vup_.../content
# stop a job that is waiting or running
curl -X POST http://127.0.0.1:7432/v1/video/upscale/jobs/vup_.../cancel
```

| Field | Default | Description |
|---|---|---|
| `video` | required | The clip: mp4, webm or ogv (what the file starts with is checked, not its name) |
| `resolution` | twice the clip's short side, at most 1080 | The short side of the result, in pixels. It has to be larger than the clip's, and the long side of the result may not pass 1920 |
| `model` | the first one set up | `seedvr2-3b` or `seedvr2-7b` |
| `format` | `webm` | `webm` or `ogv` (Ogg Theora, for [Godot](#ogg-theora-for-godot)) |
| `seed` | `42` | The same clip, settings and seed give the same result |

- **Limits:** a clip of 0.5 to 15 seconds, at most 1280x720 (or 720x1280) and at least 64
  pixels a side. Anything else is refused with a 400 that says what the limit is.
- **Time:** about two seconds a frame on a 16 GB RTX 4070 Ti Super, about 45 seconds of work
  for each second of a 24 fps clip. A 124-frame clip, 864x480 to 1728x960, took 229 s with the
  3B model and 285 s with the 7B. A 25-frame 640x352 clip, to 1280x704, took 30 s. The first
  job after chat has been running also pays for the model switch.
- **The language model is unloaded while a job runs**, as for images and video: chat gets 503
  with `Retry-After` until the quiet period after the last job.
- **3B or 7B:** on the same clip the 3B is crisper (sharpness measured with the Laplacian
  variance: 43 against 25 for the 7B, from 4 for a plain resize) and faster; the 7B is softer and a bit
  more natural. 3B is the default. Both added no flicker: the brightness changed from frame to
  frame as much as in the source.
- The sound of the upload is kept. The result carries no metadata, only the encoder name.
- A job's reply has `status`, `progress` (the stage: `waiting for the GPU`, `upscaling`,
  `encoding`), `source_size`, `resolution`, `duration_seconds` and, once completed, a
  `content_url`. At most four jobs may wait or run (429 beyond that). Jobs are kept in memory:
  a restart forgets them, a finished one is forgotten after an hour, and the newest two
  clips are kept (410 once removed).
- An upload is read by `ffmpeg` as the kind of file it was found to be, from disk only (no
  playlists or links to other files), and what comes out is an H.264 copy that is checked
  before the GPU is used. SeedVR2's program runs offline, with none of Inferix's own
  environment, and without a saved Hugging Face token.

### Setup

It needs `ffmpeg_path` (with `libx264`, `libvpx-vp9` and, for `ogv`, `libtheora`), an image
model in `[[media.models]]` (as for 3D models, it holds the GPU), a checkout of SeedVR2's
command-line program, a Python with CUDA PyTorch, and the weights:

```bash
git clone https://github.com/numz/ComfyUI-SeedVR2_VideoUpscaler.git seedvr2
git -C seedvr2 checkout f7362118d67db1045f4374428a0f5c814c7d0b7a   # what this was tested with
python -m venv seedvr2-venv
seedvr2-venv/bin/pip install torch torchvision --index-url https://download.pytorch.org/whl/cu128
seedvr2-venv/bin/pip install -r seedvr2/requirements.txt           # Windows: seedvr2-venv\Scripts\pip
```

Weights, into one folder (check each with `sha256sum`; the quantised GGUF files are by
[cmeka](https://huggingface.co/cmeka/SeedVR2-GGUF), the VAE is from
[numz](https://huggingface.co/numz/SeedVR2_comfyUI), all Apache 2.0):

| File | Size | Where | SHA-256 |
|---|---|---|---|
| `ema_vae_fp16.safetensors` | 501 MB | `numz/SeedVR2_comfyUI` at `09ced71023636e9bc8cdf9cdecfb2625d1e691e8` | `20678548f420d98d26f11442d3528f8b8c94e57ee046ef93dbb7633da8612ca1` |
| `seedvr2_ema_3b-Q4_K_M.gguf` | 2.0 GB | `AInVFX/SeedVR2_comfyUI` at `d815ba1097e3bb6afb121f961545782ae0bbdaa8` | `e665e3909de1a8c88a69c609bca9d43ff5a134647face2ce4497640cc3597f0e` |
| `seedvr2_ema_7b-Q4_K_M.gguf` | 4.8 GB | `AInVFX/SeedVR2_comfyUI` at `d815ba1097e3bb6afb121f961545782ae0bbdaa8` | `db9cb2ad90ebd40d2e8c29da2b3fc6fd03ba87cd58cbadceccca13ad27162789` |

A model is offered when its file is in the folder, so the 7B can be left out.

```toml
[media.video_upscale]
python    = "/path/to/seedvr2-venv/bin/python"
code_dir  = "/path/to/seedvr2"
model_dir = "/path/to/seedvr2-weights"
# model_3b     = "seedvr2_ema_3b-Q4_K_M.gguf"
# model_7b     = "seedvr2_ema_7b-Q4_K_M.gguf"
# timeout_secs = 3600
```

The models' blocks are partly kept in system memory (16 of them for the 3B, 32 for the 7B) and
the picture is processed in tiles, which is what lets them share a 16 GB card.

## Speech

`POST /v1/audio/speech` speaks text with [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M)
and returns a WAV file. It runs on the CPU, so the loaded models stay where they are and
speech works while an image is being made.

### Setup
1. The Windows build of [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx/releases)
   **1.x** (tested: 1.13.8). Do not use 2.x: it silently leaves out numbers, dates, prices
   and words that are not in its dictionary.
2. The `kokoro-multi-lang-v1_0` model from the same project's
   [`tts-models`](https://github.com/k2-fsa/sherpa-onnx/releases/tag/tts-models) release,
   unpacked into a folder whose path is plain ASCII.
3. Add `[media.speech]` to `config.toml` (see [config.example.toml](config.example.toml)).

### Request
```bash
curl http://127.0.0.1:7432/v1/audio/speech \
  -H "Content-Type: application/json" \
  -d '{"input": "The build finished at 3:45 pm.", "voice": "af_heart"}' \
  -o speech.wav
```

| Field | Default | Notes |
|-------|---------|-------|
| `input` | required | Up to 4096 characters, in the language of the voice |
| `voice` | `default_voice` | One of the 49 voices below; an unknown name lists them all |
| `speed` | 1.0 | 0.25 to 4 |
| `model` | by voice | `kokoro-82m`, `zipvoice` or `pocket-tts`; see [Cloned voices](#cloned-voices) |
| `response_format` | `wav` | The only one |

| Prefix | Language | Voices |
|--------|----------|--------|
| `af_` `am_` | American English | 11 female, 9 male |
| `bf_` `bm_` | British English | 4 female, 4 male |
| `ef_` `em_` | Spanish | `ef_dora`, `em_alex`, `em_santa` |
| `ff_` | French | `ff_siwis` |
| `hf_` `hm_` | Hindi | `hf_alpha`, `hf_beta`, `hm_omega`, `hm_psi` |
| `if_` `im_` | Italian | `if_sara`, `im_nicola` |
| `pf_` `pm_` | Brazilian Portuguese | `pf_dora`, `pm_alex`, `pm_santa` |
| `zf_` `zm_` | Mandarin | 4 female, 4 male |

The model's five Japanese voices are not offered: its lexicon reads kanji as Chinese.
Kokoro has no other English accents. Voices speak their own language, so write the text
in it. Requests are spoken one at a time.

English text is made plain first (curly quotes and dashes become plain ones, accents come
off letters, emoji and other scripts are left out) and is spelled out where it has a sign
such as a pound or degree. Other languages keep their letters. Windows hands the program
its text in the system code page; Inferix allows for Windows-1252, the usual one. On
another code page only ASCII text can be spoken by non-English voices, and others are
refused with a message.


### Cloned voices

`zipvoice` and `pocket-tts` speak in the voice of a reference clip, which gives a game as
many characters as it has clips. Both run through the same `sherpa-onnx` program on the
CPU, in English.

1. Models, from the same project's releases: `sherpa-onnx-zipvoice-distill-int8-zh-en-emilia`
   and `sherpa-onnx-pocket-tts-int8-2026-01-26` (`tts-models`), and `vocos_24khz.onnx`
   (`vocoder-models`). Set `zipvoice_dir`, `zipvoice_vocoder` and `pocket_dir`.
2. A voices folder (`voices_dir`, plain ASCII path). Each clip is `name.wav` (5 to 30
   seconds of one voice, mono) with `name.txt` beside it holding exactly the words spoken,
   saved as UTF-8. ZipVoice needs the transcript; Pocket TTS does not. Names use letters,
   digits, `-` and `_`.
3. Ask by clip name: `{"model": "zipvoice", "voice": "old-woman", "input": "..."}`. Without
   `model`, a name that is not a Kokoro voice picks `clone_model`.

Neither model changes `speed`; a request that sets it is refused. Numbers are spelled out
first for both: ZipVoice leaves digits out ("3:45" lost its "3") and Pocket TTS garbled
"$5.50". A line of 7 to 10 seconds took 3 to 42 seconds to speak on this machine, against
2 for Kokoro, and ZipVoice crashed once when asked for another speed, so use them for
lines that are made once and kept.

Check what was said, not only how it sounds. Transcribing results with a speech
recogniser (Whisper base.en through `sherpa-onnx-offline`) showed: ZipVoice repeated the
text faithfully with a 12-second clip but invented words ("rainbows") with a 25-second
clip, so use clips of about 5 to 15 seconds and an exact transcript; Pocket TTS often
mangles the first word or two of a line ("Meet me" became "We need to") and varies from run
to run, so listen to each line before keeping it. Likeness varies and the labels of the public clip sets are machine-made:
listen before using a clip. The [LibriVox Character
Voices](https://huggingface.co/datasets/RPGForgeAI/librivox-character-voices) set (CC0 for
its LibriVox drama clips, CC BY 4.0 for LibriTTS-R and VCTK clips, which also include
Scottish, Irish and other accents) has 3,713 clips with transcripts. Its card asks that
clips not be used to impersonate the real readers.

### Designed voices

Kokoro has fixed voices and the cloners need a recording. `POST /v1/audio/voices/design` makes
a voice from a description, with [Qwen3-TTS](https://github.com/QwenLM/Qwen3-TTS) (Apache-2.0),
and says a line in it. Keep the voice with `save_as`, and every later line can be spoken in it
through `/v1/audio/voices/speak`, in any language the model has:

```bash
curl http://127.0.0.1:7432/v1/audio/voices/design -H 'Content-Type: application/json' -d '{
  "description": "Gruff old man in his sixties, deep raspy voice, slow, tired and sarcastic.",
  "input": "Another storm coming in. Mark my words, the harbour will be empty by morning.",
  "language": "English", "save_as": "old-sailor"}'
curl http://127.0.0.1:7432/v1/audio/voices/speak -H 'Content-Type: application/json' -d '{
  "voice": "old-sailor", "language": "Spanish",
  "input": "Las redes están rotas otra vez. Aquí ya nadie arregla nada."}'
curl http://127.0.0.1:7432/v1/audio/voices/jobs/qtts_...            # status
curl -o line.wav http://127.0.0.1:7432/v1/audio/voices/jobs/qtts_.../content
```

- Each call answers `202` with a job; poll it, then fetch a WAV. `.../cancel` stops it. At most
  four jobs wait or run at once (`429` after that), so a batch of lines is sent as they finish.
- `language` is `Auto` (the default), `English`, `Spanish`, `French`, `German`, `Italian`,
  `Portuguese`, `Russian`, `Chinese`, `Japanese` or `Korean`. `seed` repeats a take. `input` may
  be up to 800 characters, and a `description` up to 600.
- `save_as` keeps the first take as a clip in `voices_dir` (letters, digits, `-` and `_`; an
  existing name is refused, never overwritten). The clip's words are the `input` of the design
  call, so make it one short, clear sentence. The clip then also appears under ZipVoice and
  Pocket TTS, which speak English only.
- Speech takes about four times as long to make as to play (a 5-second line in about 25
  seconds on a 16 GB RTX 4070 Ti Super, plus loading the model), and the job takes the GPU as an
  image job does, so chat waits. It suits batches of game dialogue, not live speech.
- The model is listed in `/v1/media/models` as `qwen3-tts`, type `voice-design`, with the
  languages and the saved voices.

Setup, with a Python environment of its own (about 4 GB of GPU memory):

```bash
git clone https://github.com/QwenLM/Qwen3-TTS.git qwen3-tts-code
git -C qwen3-tts-code checkout 022e286b98fbec7e1e916cb940cdf532cd9f488e   # what this was tested with
python -m venv qwen3-tts-venv
qwen3-tts-venv/bin/pip install torch torchaudio --index-url https://download.pytorch.org/whl/cu128
qwen3-tts-venv/bin/pip install ./qwen3-tts-code                      # Windows: qwen3-tts-venv\Scripts\pip
```

Weights, each model in its own folder of one parent folder: `voicedesign-1.7b` from
`Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign` at `5ecdb67327fd37bb2e042aab12ff7391903235d3` and
`base-1.7b` from `Qwen/Qwen3-TTS-12Hz-1.7B-Base` at `fd4b254389122332181a7c3db7f27e918eec64e3`
(about 4.5 GB each). Each needs `config.json`, `generation_config.json`, `merges.txt`,
`preprocessor_config.json`, `tokenizer_config.json`, `vocab.json`, `model.safetensors` and the
`speech_tokenizer/` folder with its four files. `model.safetensors` is 3,833,402,552 bytes in the
design model and 3,857,413,744 in the base model.

```toml
[media.voice_design]
python    = "/path/to/qwen3-tts-venv/bin/python"
model_dir = "/path/to/qwen3-tts-models"
# script       = "scripts/media/qwen_tts.py"
# timeout_secs = 900
```

It also needs an image model (it takes the GPU as an image job does), and `voices_dir` from
`[media.speech]` for `save_as` and `/speak`.

## Music

`POST /v1/audio/music` makes a piece of music from a description, as a job: the reply has a
`poll_url`, and a finished job has a `content_url` with the track. Four models can do it, each
set up on its own; a request that names none gets the first one in this table that is set up.

| `model` | Made with | Length | Lyrics | License of the weights | In something you sell? |
|---|---|---|---|---|---|
| `ace-step-xl` | [ACE-Step 1.5](https://github.com/ace-step/ACE-Step-1.5) XL, 48 kHz stereo | 10 s to 10 min | yes | MIT | yes |
| `ace-step-xl-sft` | ACE-Step 1.5 XL SFT: the same size, a different sound (brighter than turbo in listening), 50 steps so slower | 10 s to 10 min | yes | MIT | yes |
| `ace-step` | ACE-Step 1.5, the standard size | 10 s to 10 min | yes | MIT | yes |
| `stable-audio-open` | [Stable Audio Open 1.0](https://huggingface.co/stabilityai/stable-audio-open-1.0), 44.1 kHz stereo | 1 to 47 s | no | Stability AI Community License | under its revenue limit |
| `musicgen` | [MusicGen](https://huggingface.co/facebook/musicgen-stereo-medium), 32 kHz stereo | 1 to 30 s | no | CC BY-NC 4.0 | **no**, personal use only |

Every job repeats its model's `license` and `commercial_use`. `/v1/media/models` lists each
music model with those two and its `min_seconds`, `max_seconds`, `max_loop_seconds`, `lyrics`
and `output_formats`.
Read the licenses themselves before you ship anything.

```bash
curl http://127.0.0.1:7432/v1/audio/music \
  -H "Content-Type: application/json" \
  -d '{"prompt": "dark dungeon ambience, low drones, distant choir", "duration_seconds": 60, "format": "ogg"}'
# {"id": "music_...", "status": "queued", "poll_url": "/v1/audio/music/jobs/music_...", ...}

curl http://127.0.0.1:7432/v1/audio/music/jobs/music_...              # status and stage
curl -o dungeon.ogg http://127.0.0.1:7432/v1/audio/music/jobs/music_.../content
curl -X POST http://127.0.0.1:7432/v1/audio/music/jobs/music_.../cancel
```

| Field | Default | Description |
|-------|---------|-------------|
| `prompt` | required | The music: genre, instruments, mood. Up to 500 characters |
| `lyrics` | none | ACE-Step only: words to sing, with `[verse]` and `[chorus]` marks. Without them the track is instrumental |
| `duration_seconds` | `30` | See the table above. A track can come out a fraction of a second short |
| `model` | `ace-step-xl` | See the table above |
| `seed` | random | Returned with the job. ACE-Step does not give the same track twice for one seed |
| `bpm` | chosen by the model | ACE-Step only: tempo, 30 to 300. See [Tempo, key and style](#tempo-key-and-style) |
| `time_signature` | chosen by the model | ACE-Step only: `2/4`, `3/4`, `4/4` or `6/8` |
| `keyscale` | chosen by the model | ACE-Step only: a key such as `C major`, `A minor`, `F# minor` or `Bb major` |
| `planner` | `4b` | ACE-Step only: which planner composes a new track, `4b` or `1.7b` (offered if its file is there; listed as `planners` in `/v1/media/models`). New tracks only. See [Planner and temperature](#planner-and-temperature) |
| `temperature` | planner's own (0.85) | ACE-Step only: how freely the planner chooses, 0.1 to 1.5. New tracks only |
| `guidance` | 4 (`[media.music.ace]`) | 1 to 10: how closely the 50-step renderer follows the description and the clip. For `ace-step-xl-sft` new tracks and the `add` and `accompany` modes only; refused for the turbo models and the other makers. Echoed in the reply; listed in `controls` where it applies. Both 4 and 7 sounded fine on real music, with slight differences in tone |
| `style` | none | A named style that supplies words and a tempo to start from; `prompt` then adds to it and may be left out |
| `bit_depth` | `16` | `16`, `24` or `32` (32-bit floating point), for WAV from the ACE-Step models. See [File quality](#file-quality) |
| `peak_dbfs` | none | Turn a track down so its highest sample is at most this many dB below full scale, from `-24` to `0`. See [File quality](#file-quality) |
| `format` | `wav` | `wav`, or `ogg` (Ogg Vorbis, what Godot streams; needs `ffmpeg_path`) |
| `loop` | `false` | `true` makes a seamless loop of `duration_seconds`. See below |

### Playing a guide as a real instrument

`POST /v1/audio/perform` takes a plain rendering of your own notes (the guide) and plays the
same part again as a real instrument, with ACE-Step XL. The result has the guide's length,
sample rate, channels and level (a little quieter if matching it would clip), so stems made one
at a time still line up. It needs
`ace-step-xl` and `ffmpeg`; `/v1/media/models` marks that model with `"perform": true`.

The body is JSON. The reply is a music job: follow it, fetch the WAV and cancel it at
`/v1/audio/music/jobs/{id}`, as above.

| Field | Default | Description |
|-------|---------|-------------|
| `guide_wav_base64` | required | The guide: a mono or stereo WAV (16 or 24-bit, or 32-bit float), 8 to 192 kHz, 0.1 to 599 seconds |
| `instrument_prompt` | required | What should play it, up to 500 characters: `solo cello, expressive bowed performance, unaccompanied` |
| `strength` | `0` | `0` keeps closest to the guide, `1` plays most freely. There are four levels: 0 to 0.2, 0.3 to 0.5, 0.6 to 0.8 and 0.9 to 1 |
| `bpm`, `keyscale` | none | The guide's tempo and key, if you know them |
| `seed` | random | Returned with the job |
| `model` | `ace-step-xl` | The only one |

A request may be up to 256 MB, which holds the full length in 16 or 24-bit and about 9 minutes
of 32-bit float stereo.

What to expect, from a trial on rendered guides:

* Chords on guitar kept their timing and notes at every strength.
* A fast bass line drifted by up to 0.3 s above `strength` 0: send 0 for bass.
* A slow solo line was harder to measure. Its note starts came out soft, some tens of
  milliseconds from the guide's.

Listen before you rely on a part. The result is always 16-bit.

### Planner and temperature

A new ACE-Step track is first planned (tempo, key, structure) by a language model, then rendered.
`planner` picks the 4-billion-parameter planner (`4b`, the default) or the 1.7-billion one (`1.7b`,
faster and, in a test, less sticky about tempo); `temperature` sets how freely it chooses. Measured
on one prompt over four seeds: the 4B planner chose 81 to 88 BPM at every temperature, so temperature
widens the **sound** (the spread of brightness grew from 144 to 1198 Hz between 0.4 and 1.3), not the
tempo; the 1.7B chose 75 to 130 BPM. Send `bpm` when tempo matters. Both fields apply only to a track
the planner composes (no `mode`, or `mode: match`). The reply echoes `planner` and `temperature`.
Details in `docs/music-tempo-test.md`.

### File quality

For what steers a result and what does not, including why there is no negative prompt, see
`docs/music-prompting-guide.md`.

ACE-Step tracks are 48 kHz stereo. By default they are 16-bit WAV, and **their highest sample is at
full scale (0 dBFS)**: there is no headroom for a mastering chain, and an ogg encoder or any
gain can clip them. Two fields change that:

- `bit_depth`: `24` (24-bit integers) or `32` (32-bit floating point). 16-bit stays the default so
  nothing changes for existing clients. 24 or 32 is for ACE-Step WAV only (loops included): `format:
  ogg` and the other models are refused (ogg is lossy; MusicGen and Stable Audio write 16 bits).
- `peak_dbfs`: for example `-1` for a delivery master or `-3` to `-6` for a track you will master
  yourself. It lowers the whole track to that level and leaves a quieter track alone. It is a
  **sample** peak, not a true peak: leave a little more (`-1.5`) if a platform checks true peak.
  It works with every model, with `loop` and with `format: ogg` (the level is set before encoding).

When either field is used, the renderer writes 32-bit floating point and Inferix does the level
change in that, so nothing is lost on the way; a track going down to 16 bits gets a little dither.
A loop is cut in floating point when either field is used. Audio files you send are read at 16
bits; that costs nothing audible, because the model works from a compressed picture of the clip, and
the level and depth apply to what comes back. The reply echoes `bit_depth` and `peak_dbfs`. Measured on a 20 s track: 16-bit 3.4 MB, 24-bit
5.1 MB, 32-bit 6.8 MB; peaks 0.00, 0.00 and -3.00 dBFS for `bit_depth` 24, and `bit_depth` 32 with
`peak_dbfs: -3`.

### Tempo, key and style

A tempo written in the prompt is **not read**. The composer chooses its own tempo from the
description (81 BPM for "deep house", whatever the prompt says), and the track follows it. Send
`bpm` instead: in a test at 100, 124 and 150 the tracks came out at 100, 122 to 125 and 148 to
152 (`docs/music-tempo-test.md`). The model treats `bpm`, `time_signature` and `keyscale` as a
starting point, not a metronome, and they work best in the usual ranges (`bpm` 60 to 180, `4/4`).
They apply to a new track and to `mode: match`; with any other `mode` the clip's own tempo and
key are kept, and the request is refused. `musicgen` and `stable-audio-open` take none of them.

```json
{"style": "deep-house", "prompt": "rainy night, soft piano", "bpm": 118, "keyscale": "A minor"}
```

`style` puts a description in front of your `prompt` (the model weights the first words most) and
supplies a tempo unless you send `bpm`. The styles, with their tempos, are `house` 124,
`deep-house` 122, `tech-house` 126, `techno` 132, `trance` 138, `drum-and-bass` 174, `dubstep` 140,
`synthwave` 100, `lofi` 80, `hip-hop` 90, `ambient` 70, `chiptune` 140 and `cumbia` 95; they are
listed in `/v1/media/models` as `styles`, with `controls` naming the fields a model takes. The job
reply repeats `bpm`, `time_signature`, `keyscale` and `style`. Keep the prompt about style, mood and
instruments, and leave tempo and key out of it.

### Loops

For level music that repeats, add `"loop": true`:

```json
{"prompt": "dark dungeon ambience, low drones", "duration_seconds": 30, "loop": true, "format": "ogg"}
```

Inferix generates 20 seconds more than you asked for, cuts the loop from the middle (models fade
in and out at the ends) and blends the 4 seconds that follow the cut into the start. The file is
exactly `duration_seconds` long, and its first sample follows on from its last.

| `model` | Loop length |
|---|---|
| `ace-step-xl`, `ace-step` | 10 s to 9 min 40 s |
| `stable-audio-open` | 10 to 27 s |
| `musicgen` | not available: its tracks are too short to cut one from |

A loop is instrumental, so `loop` and `lyrics` do not go together. The player has to loop the
file: in Godot, turn on **Loop** in the Import dock for an `.ogg`, or set **Loop Mode** to
Forward for a `.wav`.

### Working from a clip

`ace-step-xl` and `ace-step` can also start from music you already have. Send the same request
as `multipart/form-data`, with the file in `audio` and what to do with it in `mode`:

| `mode` | You send | You get | Its own fields |
|---|---|---|---|
| `extend` | a clip | the clip, continued | `duration_seconds`: length of the whole track. Default: 30 s more than the clip |
| `replace` | a clip | the clip with one part regenerated from the music around it. See [below](#what-replace-does) | `start` and `end`, in seconds, both required |
| `restyle` | a clip, and optionally a second in `audio2` | the same tune in the style of `prompt`, with the sound of `audio2` if it is sent | `strength`, 0 to 1: how much of the original to keep. Default `0.6` |
| `match` | a clip | a new tune that sounds like the clip | `duration_seconds`, `lyrics` and `loop`, as for any new track |
| `merge` | two clips, in `audio` and `audio2` | the first turning into the second, with a transition written between them | none; `prompt` is optional |
| `add` | a clip | one instrument playing along with the clip, on its own. See [below](#adding-an-instrument) | `instrument`, required; `prompt` is optional |
| `accompany` | a clip of real music (not a lone voice) | extra parts for the clip (drums, bass and so on). See [below](#what-accompany-does) | `prompt` says what the band plays, `instrument` names the parts (2 to 6, comma-separated, from the `add` list; default drums, bass, guitar, keyboard); both optional |

```bash
# Make 30 seconds of village music two minutes long
curl http://127.0.0.1:7432/v1/audio/music \
  -F audio=@village.ogg -F mode=extend -F duration_seconds=120 \
  -F prompt="medieval village music, lute and flute" -F format=ogg

# The part from 0:10 to 0:20 again, as another take
curl http://127.0.0.1:7432/v1/audio/music \
  -F audio=@village.ogg -F mode=replace -F start=10 -F end=20 -F prompt="same lute melody"

# The village theme turning into the boss fight
curl http://127.0.0.1:7432/v1/audio/music \
  -F audio=@village.ogg -F audio2=@boss.ogg -F mode=merge -F format=ogg
```

The reply and the polling are the same as for any music job, and `model`, `seed` and `format`
work as usual. A few things to know:

- Clips can be wav, ogg, mp3 or flac, and need `ffmpeg_path` in `[media]`. They are read as 48 kHz
  stereo.
- A clip is 5 seconds to 10 minutes (10 seconds or more for `merge`), and a result is at most
  10 minutes. A request is at most 64 MB, so send long clips as ogg or mp3.
- `extend` rewrites the last 3 seconds of the clip along with the new music, so that a fade-out
  does not end up in the middle.
- `merge` rewrites the last 8 seconds of the first clip and the first 8 of the second, around the
  transition. The result is as long as the two clips together.
- Run a mode again for another take. They take 6 to 15 seconds each on an RTX 4070 Ti Super.
- `/v1/media/models` lists the `modes` of each music model.

#### What `replace` does

`replace` regenerates the part from the music around it, so the result keeps the clip's
instruments, tempo and character: it is for taking another version of a bar that went wrong, not
for changing what plays. In a test (a 20 s house track, windows of 1, 2, 3, 6 and 12 s) the tempo
held in every window, the music outside the window was kept (0 to 3% different on the turbo model, 7% on the base model), and a flute
prompt and a pluck prompt gave nearly the same result (the difference between them was 2 to 4%,
against 45% from the original). A `bpm` in the request made no difference. The repaint was about
1 dB quieter than the clip on the turbo model (on the base model, level with it). To change an
instrument, use `add` (a part for one instrument) or `restyle` (the same tune in another style).
Details in `docs/music-tempo-test.md`.

#### What `accompany` does

`accompany` writes extra parts (by default drums, bass, guitar and keyboard) to go with music you
give it, using the ACE-Step base model (the same one `add` needs, so it is offered where `add` is).
**Give it real music: a mix with a gap, or a stem of instruments. It does not work on a lone
voice**: listened to, a sung line with nothing under it came back as noise, or as the voice with
nothing added, however it was set (tested on the Q8 and full-precision files, guidance 4 and 7, the
whole-clip window, and the official Python code, which behaves the same). Given a techno mix with the
drums removed, and a stem of instruments, the added drums and band were rated usable. Measuring
loudness and spectrum did not catch the noise, so check results by ear. The result is a new take of
the piece, as long as your clip, and may rework some of the clip: use it as the track, or lower the
original under it.

`instrument` chooses the parts, for example `strings, synth` or `drums, bass`; names are the same as
for `add`, repeated names count once, and two to six are needed because with **one** part the model
returns the clip nearly unchanged (measured on the sung clip: the clip at 0.94, new parts at 0.017).
On real music the names changed the sound a lot (rhythm parts gave low-heavy output, brass and
woodwinds mid-range). Listening: drums and bass sets were good; sets with `strings` were garbled or
thin in five renders out of five, so prefer rhythm parts and check the others by ear. Details in
`docs/music-tempo-test.md`. `add` writes one named instrument; `accompany` writes several.

```bash
curl http://127.0.0.1:7432/v1/audio/music \
  -F audio=@mix-with-a-gap.wav -F mode=accompany -F prompt="house drums, warm pads, crisp hi-hats"
```

### Adding an instrument

`"mode": "add"` writes a part for one more instrument. The result is **that instrument alone**,
as long as the clip and in time with it, so you can set its volume, mute it or ask for another
take without touching the original.

```bash
curl http://127.0.0.1:7432/v1/audio/music \
  -F audio=@tavern.ogg -F mode=add -F instrument=drums \
  -F prompt="folk rock drum kit, lively groove" -F format=ogg
```

`instrument` is one of `drums`, `bass`, `guitar`, `keyboard`, `percussion`, `strings`, `synth`,
`fx`, `brass` or `woodwinds` (drums and bass are the ones listened to on real music; give it music
with a gap, not a lone voice, which fails: see [`accompany`](#what-accompany-does)). It takes about
12 seconds for a 40-second clip. It is offered on `ace-step-xl`, and needs the XL base model:
`acestep-v15-xl-base-Q8_0.gguf` (5.3 GB, from the same repository as the other ACE-Step files) in
`model_dir`.

### Borrowing the GPU

Like images, a music job borrows the GPU: the language model stops, and comes back on the first
chat request after the quiet period. On an RTX 4070 Ti Super, with XL: 11 seconds for a
30-second track, 24 seconds for 3 minutes and about a minute for 10 minutes, using about 8 GB.
MusicGen took 29 seconds for a 15-second track.

### Setup

- **ACE-Step.** Build [acestep.cpp](https://github.com/ServeurpersoCom/acestep.cpp) (CMake, with
  `-DGGML_CUDA=ON`) and download the GGUF files from
  [Serveurperso/ACE-Step-1.5-GGUF](https://huggingface.co/Serveurperso/ACE-Step-1.5-GGUF): the VAE,
  the text encoder, the 4B LM and one or both turbo models, about 13 GB for both.
- **MusicGen.** Download `facebook/musicgen-stereo-medium` (4 GB). It runs in the same Python as
  Stable Audio Open.
- **Stable Audio Open** needs nothing beyond its [sound effects setup](#sound-effects).
- **Ogg** needs `ffmpeg_path` in `[media]`, with an ffmpeg that has `libvorbis`.

```toml
[media.music.ace]
bin_dir   = "/path/to/acestep.cpp/build/Release"   # ace-lm and ace-synth, with their libraries
model_dir = "/path/to/ace-step-models"
# device       = "CUDA0"
# lm           = "acestep-5Hz-lm-4B-Q8_0.gguf"
# xl           = "acestep-v15-xl-turbo-Q8_0.gguf"
# guidance     = 4.0   # default for the SFT model, add and accompany; a request can set 1 to 10
# standard     = "acestep-v15-turbo-Q8_0.gguf"
# timeout_secs = 600

[media.music.musicgen]
python    = "/path/to/venv/bin/python"
model_dir = "/path/to/musicgen-stereo-medium"
# script       = "scripts/media/musicgen.py"
# timeout_secs = 300
```

## Stems

`POST /v1/audio/stems` splits a finished track into `vocals`, `drums`, `bass` and `other`, with
[Demucs](https://github.com/adefossez/demucs) (MIT). It works on any music, not only tracks made
here. It runs on the CPU, so it does not borrow the GPU and chat keeps running (about 10% slower
while a track is being split, on the dev machine).

```bash
curl http://127.0.0.1:7432/v1/audio/stems -F audio=@tavern.ogg -F format=ogg
# {"id": "stems_...", "status": "queued", "poll_url": "/v1/audio/stems/jobs/stems_...", ...}

curl http://127.0.0.1:7432/v1/audio/stems/jobs/stems_...
# {"status": "completed", "stems": {"vocals": "/v1/audio/stems/jobs/stems_.../content/vocals", ...}}

curl -o drums.ogg http://127.0.0.1:7432/v1/audio/stems/jobs/stems_.../content/drums
curl -X POST http://127.0.0.1:7432/v1/audio/stems/jobs/stems_.../cancel
```

- Send the track as `multipart/form-data` in `audio`: wav, ogg, mp3 or flac, up to 10 minutes and
  64 MB. `format` is `wav` (the default) or `ogg`.
- All four stems come back at 48 kHz stereo and the same length, so they play in step.
- All four are always returned. One that the music has none of is close to silent.
- A 40-second song takes about 20 seconds. Jobs run one at a time, and the stems of the last two
  finished jobs are kept.

### Setup

It needs `ffmpeg_path` in `[media]`, and a Python with Demucs:

```bash
python -m venv stems-venv
stems-venv/bin/pip install demucs==4.1.0 soundfile          # Windows: stems-venv\Scripts\pip
HF_HOME=/path/to/stems-models stems-venv/bin/python -c \
  "from demucs.pretrained import get_model; get_model('htdemucs')"   # downloads 84 MB, once
```

The download goes through the Hugging Face library, which attaches a saved login token if you
have one; set `HF_HUB_DISABLE_IMPLICIT_TOKEN=1` for that command if you would rather it did not.
Inferix itself always runs Demucs offline and without a token.

```toml
[media.music.stems]
python    = "/path/to/stems-venv/bin/python"
model_dir = "/path/to/stems-models"          # the HF_HOME above
# script       = "scripts/media/stems.py"
# threads      = 8                           # CPU threads; 0 leaves it to PyTorch
# timeout_secs = 900
```

## Note-by-note editing

Two endpoints that together let an app put a piano roll on a recording. `/v1/audio/midi` hears
the notes, with [Basic Pitch](https://github.com/spotify/basic-pitch); `/v1/audio/notes` takes
the notes back after they have been edited and plays the changed bars into the recording, with a
SoundFont. Both run on the CPU and answer directly, in seconds: there is no job to poll.

**1. Get the notes.**

```bash
curl http://127.0.0.1:7432/v1/audio/midi -F audio=@bass.ogg -F part=bass
# {"notes": [{"start": 0.52, "end": 1.01, "pitch": 40, "velocity": 71}, ...],
#  "tempo": {"bpm": 118.4, "beats_per_bar": 4, "beats": [0.52, 1.03, ...], "downbeats": [0.52, 2.55, ...],
#            "estimated": true}, ...}
```

| Field | Default | Description |
|---|---|---|
| `audio` | required | wav, ogg, mp3 or flac, up to 10 minutes and 64 MB |
| `part` | `melody` | `melody` or `bass`: one note at a time, in that register. `all`: everything heard, chords included |
| `format` | `json` | `json`, or `mid` for a MIDI file of the same notes |

Times are in seconds from the start of the file. `pitch` is a MIDI note number (60 is middle C)
and `velocity` is 1 to 127. A note may also carry `bends`: its pitch in semitones above or below
the note, at evenly spaced moments from its start to its end (`[0, 0.4, 1.1, 1.9]` is a slide up
by nearly two semitones). Only a note that bends by half a semitone or more has it, and only when
nothing else sounds with it, because a channel has one pitch wheel. A `format=mid` file has no
bends.

`tempo` is an **estimate** of the whole recording, for drawing a piano roll on a grid: `bpm`, the
time of every `beat`, and the `downbeats` (the first beat of each bar). The tempo is the mean
spacing of the beats, so it is good to about a percent on music with a steady beat. The bar lines
are a guess that bars are four beats long and begin on the loudest of the four positions, so check
them by ear; music in three, or with a loud second beat, will come out wrong. Beat trackers also
lose octaves: a slow piece may come back at double its felt tempo (a calm piano track did), so let
the user halve or double it. `tempo` is `null`
for a recording of under four seconds, silence, or music with no clear beat. Notes are always
returned.

**2. Change them**, in your app.

**3. Put them back.** Send the same audio, the notes, and the seconds you edited:

```bash
curl -o bass-edited.wav http://127.0.0.1:7432/v1/audio/notes \
  -F audio=@bass.wav -F "notes=<edited.json" -F instrument=bass -F start=10 -F end=18
```

| Field | Default | Description |
|---|---|---|
| `audio` | see `length` | The recording the notes came from. Leave it out to play the notes over silence |
| `length` | none | Seconds of silence to play the notes over, 0.1 to 600. Required when there is no `audio`; refused when there is |
| `notes` | required (or `tracks`) | JSON list of `{start, end, pitch, velocity}`, in seconds from the start of the file. `velocity` is optional. The whole list can be sent: only notes that sound in the edited seconds are used. Up to 20,000 |
| `instrument` | required with `notes` | A preset of the SoundFont as `bank:program` (such as `8:38`) or by name (such as `Acid Bass`; see [Choosing an instrument](#choosing-an-instrument)), a General MIDI program (0 to 127), or `piano`, `electric-piano`, `harpsichord`, `glockenspiel`, `music-box`, `vibraphone`, `marimba`, `bells`, `organ`, `guitar`, `electric-guitar`, `bass`, `electric-bass`, `violin`, `cello`, `strings`, `trumpet`, `sax`, `flute` or `synth`; or a drum kit: `drums`, `drums-room`, `drums-power`, `drums-electronic`, `drums-jazz`, `drums-brush` or `drums-orchestra` (see [Drums](#drums)) |
| `midi` | none | A MIDI file (up to 1 MB) to play, instead of `notes`, `instrument` and `tracks`: each part becomes a track, a drum part plays on a drum kit, and times follow the file's tempo. Drum notes outside the General MIDI drum map are left out |
| `tracks` | none | Several instruments at once, instead of `notes` and `instrument`: a JSON list of `{instrument, notes}`, up to 16 tracks and 20,000 notes in all (see [Several instruments](#several-instruments)) |
| `start`, `end` | required with `audio` | The seconds to replace. With no `audio` they default to the whole `length` |
| `soundfont` | `default` | Which SoundFont plays the notes: `default`, or a name from `soundfonts` in `[media.music.notes]`. `GET /v1/media/models` lists them |
| `sample_rate` | `48000` | `22050`, `24000`, `32000`, `44100` or `48000` Hz, for games that keep small files. The recording is held at 48 kHz while the notes are put in and converted at the end, so a lower rate also changes the part outside the edit |
| `format` | `wav` | `wav` or `ogg` |

The reply is the audio itself: the same length as what was sent, at 48 kHz stereo unless `sample_rate` says otherwise. From 0.15 s
before `start` it fades over to the played notes, and by 0.25 s after `end` it is the recording
again. With a 48 kHz 16-bit wav in and wav out, every sample outside that stretch is identical
to the upload. The notes are set to the level of the music around them.

What works well:

- **Send one instrument.** Everything in the file is replaced during the edited seconds, so use a
  [stem](#stems) or a track from [`mode: add`](#adding-an-instrument), and mix it back in your app.
  A bass stem is ideal. The `other` stem may hold several instruments.
- **Keep `start` and `end` tight** around the notes that changed. A note that was not heard in
  step 1 is missing from the replaced seconds.
- **Clean notes transcribe best:** piano, bass, guitar, bells. Vibrato (flute, violin) is often
  heard as the same note several times over, and singing cannot be played back by a SoundFont.

### Drums

`instrument=drums` plays the notes as a drum kit, and the other kits are chosen by name. A
drum note's `pitch` says which drum, in the General MIDI drum map, and must be from 27 to 87:
36 is the bass drum, 38 the snare, 42 the closed hi-hat, 46 the open hi-hat, 49 the crash
cymbal, 45 a low tom and 50 a high tom. `end` is how long the drum is held, which matters little.
A drum loop needs no recording:

```bash
curl -o beat.wav http://127.0.0.1:7432/v1/audio/notes \
  -F length=4 -F instrument=drums-power -F format=wav \
  -F 'notes=[{"start":0,"end":0.2,"pitch":36},{"start":0.5,"end":0.7,"pitch":38},
             {"start":1,"end":1.2,"pitch":36},{"start":1.5,"end":1.7,"pitch":38}]'
```

The reply is 4 seconds of 48 kHz stereo audio. With no recording there is no level to match,
so the notes sound as the SoundFont plays them, scaled down only if they would clip.

### Choosing an instrument

`bends` on notes are played too (up to 2,000 numbers per note, each within 12 semitones); a drum is not bent.

`GET /v1/audio/notes/instruments` lists everything `instrument` accepts, for a picker: all 128 General MIDI programs (`program`, `name`, `group`, and `alias`, the short name such as `piano` or `bass` that can be sent instead, or `null`), the `drum_kits` (`name` and `kit` number) and the `drum_pitches` range. It answers 404 when note editing is not set up.

Each SoundFont holds more than those 128 programs: variations of the same instrument (a tine or
FM electric piano, an acid, techno or FM bass, square and saw leads, a solo or section horn) and
many more drum kits (808/909, dance, effects, several room, power and jazz kits). They are listed
under `soundfonts`, one entry per SoundFont (`default`, and the names in `soundfonts`), each with
its `presets`:

```json
{"id": "8:38", "bank": 8, "program": 38, "name": "Acid Bass", "group": "Bass", "kind": "variation"}
```

`kind` is `base` (bank 0, the General MIDI sound), `variation`, or `drum_kit` (bank 128, and bank 120 where a SoundFont keeps kits that play like instruments; a kit has no `group`). Send a
preset as `instrument` by its `id` (`bank:program`, such as `8:38`, or `128:25` for a drum kit) or
by its name in any case (`Acid Bass`); the short names and program numbers above still work. A
preset is looked up in the SoundFont the request chose with `soundfont`, so the same `id` can
sound different in another one, and a preset it does not hold is refused with a 400, not played
as silence. Narrow the listing with `?soundfont=<name>`, `?group=Bass` (the General MIDI group)
and `?kind=variation` or `?kind=drum_kit`.

### Several instruments

`tracks` plays a band in one request: each entry has its own `instrument` (a name, a program
number or a drum kit) and `notes`, and the result is the mix. Send `tracks` or `notes` with
`instrument`, not both. A mistake is reported with the track it is in (`track 1: ...`).

```bash
curl -o band.wav http://127.0.0.1:7432/v1/audio/notes -F length=4 \
  -F 'tracks=[{"instrument":"drums","notes":[{"start":0,"end":0.2,"pitch":36},{"start":0.5,"end":0.7,"pitch":38}]},
              {"instrument":"bass","notes":[{"start":0,"end":0.5,"pitch":40},{"start":0.5,"end":1,"pitch":43}]}]'
```

### Setup

It needs `ffmpeg_path` in `[media]`, a General MIDI SoundFont and a Python with Basic Pitch.
Basic Pitch pins old versions of its dependencies, so on Python 3.12 install them first and it
without them:

```bash
python -m venv notes-venv                                   # Windows: notes-venv\Scripts\pip
notes-venv/bin/pip install onnxruntime librosa pretty_midi mir_eval "resampy==0.4.3" \
  scikit-learn scipy soundfile tinysoundfont "setuptools<70"
notes-venv/bin/pip install --no-deps basic-pitch==0.4.0
```

Tested with [GeneralUser GS](https://github.com/mrbumpy409/GeneralUser-GS) (32 MB). Its samples
end up in the audio you get back: its license allows commercial music, and its author notes that
they cannot be certain where every sample originally came from. Basic Pitch is Apache 2.0 and
tinysoundfont is MIT.

```toml
[media.music.notes]
python    = "/path/to/notes-venv/bin/python"
soundfont = "/path/to/GeneralUser-GS.sf2"
# script       = "scripts/media/notes.py"
# timeout_secs = 300
```

## Sound effects

`POST /v1/audio/sfx` makes a sound effect from a text description with
[Stable Audio Open 1.0](https://huggingface.co/stabilityai/stable-audio-open-1.0) or, when it
is set up, [MOSS-SoundEffect v2.0](https://huggingface.co/OpenMOSS-Team/MOSS-SoundEffect-v2.0)
(pick one with `model`). It works like image generation: the first request stops `llama-server` and starts a Python worker
that loads the model onto the GPU; chat gets 503 until the quiet period has passed after the
last job, then the language model starts again. If the worker fails on its first job,
`llama-server` is restarted at once.

### Setup

1. A Python environment with CUDA `torch`, `diffusers`, `transformers`, `accelerate`,
   `soundfile`, `torchsde`, `sentencepiece` and `einops`.
2. The model (gated on Hugging Face; accept its terms first) in the `diffusers` layout, about
   5.3 GB.
3. Add `[media.sfx]` with `python` and `model_dir` to `config.toml`.

For MOSS-SoundEffect v2.0, use a second Python environment (it needs older libraries than
Stable Audio Open), download the model, clone `OpenMOSS/MOSS-TTS` and add `[media.sfx.moss]`
with `python`, `model_dir` and `code_dir`. Both models together use a model switch of a few
seconds to a few minutes (see below), because only one holds the GPU at a time.

### Request
```bash
curl http://127.0.0.1:7432/v1/audio/sfx \
  -H "Content-Type: application/json" \
  -d '{"prompt": "footsteps on gravel", "duration_seconds": 5, "seed": 42}' \
  -o steps.wav
```

| Field | Default | Description |
|-------|---------|-------------|
| `prompt` | required | What to hear, up to 500 characters |
| `negative_prompt` | none | What to keep out |
| `duration_seconds` | `5` | 0.5 to 47 (MOSS: 30) |
| `steps` | `100` (MOSS: `50`) | 5 to 200; fewer is faster and rougher |
| `seed` | random | Same seed and text give the same clip; returned in the `X-Seed` header |
| `model` | `stable-audio-open` | `stable-audio-open` or `moss-soundeffect-v2`; the default is the first one set up |
| `response_format` | `wav` | The only format |

The answer is a stereo WAV at 44.1 kHz. A first hand test on the RTX 4070 Ti Super (while the
machine was busy) took 16 to 30 seconds per clip at 100 steps and about 5.5 GB of GPU memory.
The model is under the Stable Audio community licence, which has a revenue limit; read it
before using clips in a product.

### MOSS-SoundEffect v2.0

Apache-2.0 licence, mono at 48 kHz, up to 30 seconds. Its quality is different from Stable
Audio Open's, so having both gives a choice. Notes from testing on the RTX 4070 Ti Super:

- It uses about 13 to 14.5 GB of the 16 GB card while it runs.
- The model always works on a fixed-length latent and cuts the clip from it. Its default of 30
  seconds took 165 to 212 s per clip at 100 steps. Inferix sizes the latent to the clip plus
  `latent_margin_seconds`: a 5 s clip then takes about 4 s at 50 steps (9 s at 100). The first
  load after boot took 4 minutes, later ones 13 s.
- **Silent clips.** Some combinations of prompt, length and seed come out as silence (only
  noise, a peak of about 0.00015), in the same way every time. It was seen with a 4 s door clip
  in 6 s and in 8 s latents, so a longer latent helps but does not cure it, and the cause is
  not known. The worker checks each clip and, if its peak is below 0.001, makes it again with
  the next seed and a latent 2 s longer, up to 3 tries, then answers with an error. The seed
  that made the clip is in the `X-Seed` header.

The worker's tests run without a GPU:
`python -I scripts/sfx/test_sfx_worker.py` (needs `numpy` and `soundfile`).

## Media models

`GET /v1/media/models` tells a client what this server can make right now:

```json
{
  "device": "cuda",
  "vram_total_mb": 16376,
  "vram_used_mb": 3963,
  "loaded_model": null,
  "available_models": [
    {"id": "klein", "type": "image", "supports_edit": true, "supports_tileable": true, "loras": ["comic"],
     "sizes": {"min_side": 64, "max_side": 2048, "step": 16, "presets": ["1024x1024", "768x1344"]}},
    {"id": "kokoro-82m", "type": "tts", "supports_edit": false, "voices": ["af_heart", "..."]},
    {"id": "stable-audio-open", "type": "sfx", "supports_edit": false}
  ]
}
```

- `type` is `image`, `video`, `video-upscale`, `voice-design`, `reflection-removal`, `background-removal`, `segment`, `3d`, `similarity`, `upscale`, `music`, `stems`, `notes`, `tts` or `sfx`. An image model says whether it
  makes [tileable textures](#tileable-textures) and lists the [`loras`](#style-loras) it can
  use; the upscalers list their `scales` and `devices`, and Kandinsky its `creativity` range. A video model also lists its limits
  (`max_frames`, `min_frames`, `frame_step`, `frame_offset`, `image_input`, `end_image_input`, `max_ref_images`, `continue_clip`, `max_pixels`,
  `default_size`, `default_frames`, `fps`, `output_formats`, and `steps` with its `default`
  and either a `max` or the `choices`).
- Only configured models are listed. The `voices` list
  (not in the shared spec) holds the Kokoro voices, or the clip names for `zipvoice` and
  `pocket-tts`.
- An image model's `sizes` says what it accepts: `min_side` and `max_side` (always present),
  `step`, `max_pixels` and `presets` when set (see [Picture sizes](#picture-sizes)).
- The `notes` model (see [Note-by-note editing](#note-by-note-editing)) lists what a request may
  hold and choose: `limits` (`max_notes`, `max_tracks`, `max_bends_per_note`,
  `max_bend_semitones`, `max_audio_seconds`, `max_midi_bytes`), `sample_rates` (the values of
  `sample_rate`) and `soundfonts` (the names `soundfont` accepts, `default` first).
- The `background-removal` model (BiRefNet-lite, MIT, CPU only) is listed when
  `[media.background]` is set up. It also answers `mode=subject` and `mode=background` of
  `/v1/images/segment`; its `segment_modes` says so. The `segment` model (SAM 3) is listed when
  `[media.segment]` is set up, with the `prompts` and `outputs` it takes.
- `loaded_model` is the image or sound model that holds the GPU, or `null` while the
  language model has it.
- Memory comes from `nvidia-smi` and covers the first NVIDIA card. If `nvidia-smi` is not
  available, `device` is `cpu` and both memory fields are `null`.

## Logging

Inferix writes two independent log streams, both configured under `[logging]` in `config.toml`.

### Operational Log

Daily-rolling plain-text log files in `log_dir` (default: `logs/`):

```
logs/inferix.2025-05-17.log
logs/inferix.2025-05-18.log
...
```

Each completed request emits a structured event with:

| Field | Description |
|-------|-------------|
| `id` | Request UUID (correlates across log lines) |
| `model` | Active model name |
| `prompt_tokens` | Tokens in the prompt |
| `completion_tokens` | Tokens generated |
| `ttft_ms` | Time-to-first-token (ms) |
| `generation_ms` | Total generation time |
| `tps` | Tokens per second |
| `finish_reason` | `stop`, `length`, or `tool_calls` |

Log files older than `log_retention_days` are deleted at startup.

### Conversation Log (JSONL)

When `log_conversations = true`, each completed streaming request is appended as a JSON line to a separate daily file:

```
logs/conversations.2025-05-17.jsonl
```

**Record format:**
```json
{
  "ts": "2025-05-17T10:23:45Z",
  "id": "chatcmpl-abc123",
  "model": "Qwen3.6-27B-Q4_K_S",
  "protocol": "openai",
  "stream": true,
  "messages": [
    {"role": "system", "content": "You are a helpful assistant..."},
    {"role": "user", "content": "Explain transformer attention..."}
  ],
  "response": "The transformer attention mechanism works by...",
  "prompt_tokens": 2048,
  "completion_tokens": 312,
  "tps": 17.1,
  "finish_reason": "stop"
}
```

`messages` holds the messages sent to llama-server as text: images appear as
`[image_url]` (`[image]` on the Anthropic route), and tool definitions are not
logged.

Enable in `config.toml`:
```toml
[logging]
log_conversations = true
```

Errors in the logger (disk full, permission denied) are emitted as `WARN` events and never propagate to the inference path. Retention cleanup removes only the `.log` files: conversation `.jsonl` files are kept until you delete them.

---

## Development

Run every check (format, lint, build, tests, file sizes) before pushing:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/dev/verify.ps1
```

Building on Windows needs the Visual Studio 2022 C++ build tools.

With the server running, check tool calls end to end. For both APIs, streamed and
not, the loaded model reads a file with a tool and saves a corrected copy in a
temporary folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/deploy/smoke-tools.ps1
# or switch to a named model first
powershell -ExecutionPolicy Bypass -File scripts/deploy/smoke-tools.ps1 -Model Inkling-2-Mini
```

A switch is refused until the loaded model has been idle for
`model_idle_timeout_secs`.

To compare a new model (speed, long-context recall, coding tasks, prompts), follow
[docs/testing.md](docs/testing.md). The test code is in `scripts/eval/`, with its own
self-tests (`scripts/eval/test.ps1`). Its four short prompts fill in patterns from
[How to evaluate a new AI model for real-world coding](https://gab.ai/blog/how-to-evaluate-new-ai-model-for-real-world-coding)
(gab.ai).

To make your own quantized file from a model's original weights, see
[docs/quantizing.md](docs/quantizing.md).

## Claude Code Integration

Claude Code uses the Anthropic API at `/v1/messages`. See
[`docs/claude-code-setup.md`](docs/claude-code-setup.md); this setup has not been
tested with Claude Code yet.

## Pi Integration

Tested with [Pi](https://pi.dev) 0.73.1. Add a provider to
`~/.pi/agent/models.json`:

```json
{
  "providers": {
    "local-server": {
      "baseUrl": "http://127.0.0.1:7432/v1",
      "api": "openai-completions",
      "apiKey": "none",
      "models": [
        {
          "id": "Muse-Glimmer-1.5-30B",
          "reasoning": true,
          "input": ["text"],
          "contextWindow": 196608,
          "maxTokens": 32768
        }
      ]
    }
  }
}
```

Then, in your project folder:

```powershell
pi --provider local-server --model Muse-Glimmer-1.5-30B
```

Set `contextWindow` to the model's `context_size`, and list `"image"` in `input` only for a
model that has a vision projector (Qwen4, or `Muse-Glimmer-vision`). `id` is the `name` of a
`[[models]]` entry or the model file's name. Pi's thinking level has no effect: set
`reasoning_effort` in the Inferix config.

## Agent Integration

Inferix exposes an OpenAI-compatible `/v1/chat/completions` endpoint and an
Anthropic-compatible `/v1/messages` endpoint, so any agent or tool that speaks
either protocol can use it as a local model provider. Point the client at:

```
http://127.0.0.1:7432
```

Inferix manages its own model lifecycle. It does not implement LM Studio's
load/unload API, so configure clients to treat it as a generic OpenAI-compatible
server.

## Tested Models

One run each on the machine above, with the prompts and checks in [docs/testing.md](docs/testing.md).
Reading is how fast a long prompt is taken in; replies are the speed at that depth. The full
records (files, checksums, licences, job, page and image results) are in
[docs/model-registry.md](docs/model-registry.md), what was tried to make them faster in
[docs/optimization-history.md](docs/optimization-history.md), and the ranked advice for apps in
[docs/what-to-use.md](docs/what-to-use.md).

| Model | Set up as | Context | Reading at 98K / 188K | Replies, short / at 188K |
|-------|-----------|---------|-----------------------|--------------------------|
| **Muse-Glimmer 1.5 30B** Q4_K_XL (dense; the default) | both cards, Vulkan, ubatch 512 | 192K | 1,241 / 1,098 tok/s | 31.1 / 19.4 tok/s |
| Qwen4-35B-A3B Q6_K (mixture of experts, vision) | `CUDA0` + `Vulkan1`, ubatch 1024 | 192K | 2,198 / 1,978 tok/s | about 50 tok/s at depth |
| Gemma 4 26B-A4B Q4_K_S (mixture of experts) | `CUDA0` + `Vulkan1`, ubatch 1024 | 192K | 2,234 / 1,401 tok/s | 85.3 / 42.6 tok/s |
| GLM-4.7-Flash Q8_0 (mixture of experts) | `CUDA0` + `Vulkan1`, ubatch 1024 | 192K | 1,060 to 1,940 tok/s (page prompts) | about 71 tok/s |
| NemoChonk-Nano-95B Q4_K_XL (mixture of experts) | `CUDA0` + `Vulkan1`, ubatch 1024, `--fit on` | 192K | about 10 minutes for a 188K prompt | 23 tok/s |
| gpt-oss 120B MXFP4 | `CUDA0` + `Vulkan1`, `--fit on`, experts partly in RAM | 128K | not measured | about 25 tok/s |
| Qwen3.8-27B Q6_K_M (dense) | both cards, Vulkan | 256K | 256K in 504 s | 10.6 tok/s |
| Inkling 2 Mini Q4_K_XL | Arc card alone, ubatch 256 | 192K | 475 / 344 tok/s (189K in 705 s) | 40.1 / 22.7 tok/s |

What the measurements say:

- **Mixture-of-experts models gain from the CUDA build for the NVIDIA card and Vulkan for the Arc
  card** (reading up to 79% faster on Qwen4); dense models gained nothing (+1 to +6%), so they
  stay on the Vulkan split across both cards. Details in the
  [setup below](#the-default-setup).
- **Splitting across both cards helps most models** (Qwen3.8-27B, Glimmer, Granite 8B), but made
  Inkling 3 times slower, so Inkling runs on the Arc card alone. Per-model `devices` and
  `tensor_split` are in [`[[models]]`](#configuration-reference).
- **Glimmer's vision projector only works on the CUDA build** (it garbles output on Vulkan), so
  an entry that runs Glimmer on CUDA serves images.
- Qwen3.8-27B read 256K in 504 s and recalled a planted codeword; with a 32 GB prompt cache,
  returning to a 256K conversation took 54 s instead of a full re-read.
- Smaller models (Granite 4.2 8B, LFM3 1.7B) and the 3-bit Flash-Next are in the registry; the
  first November round, with its notes, is in [docs/model-results.md](docs/model-results.md).

### The default setup

The default is **Muse-Glimmer 1.5 30B** (Unsloth UD-Q4_K_XL, dense, text only) since 20 December
2026: it scored the same as Qwen4 on the four prompts and the coding tasks and first in the blind
page tests, at about 2.4 times slower replies. Set these in your copy of `config.example.toml`:

```toml
[backend]
binary_path          = "/path/to/vulkan-build/llama-server"
chat_template_kwargs = { reasoning_effort = "high" }
reasoning_preserve   = true
temperature          = 1.0
top_p                = 0.95
top_k                = 64
min_p                = 0.0
# --cors-origins localhost: llama-server otherwise accepts requests from any web page
extra_flags          = ["--flash-attn", "on", "--parallel", "1", "--fit", "off",
                        "--cors-origins", "localhost"]

[model]
model_path   = "/path/to/Muse-Glimmer-1.5-30B-UD-Q4_K_XL.gguf"
devices      = ["Vulkan0", "Vulkan1"]
main_gpu     = -1
tensor_split = [1.0, 2.6]                     # in `devices` order
context_size = 196608
batch_size   = 8192
ubatch_size  = 512
threads      = 8

[kv_cache]
type_k           = "f16"
type_v           = "f16"
memory_budget_mb = 32768                      # prompt cache in system RAM
```

A mixture-of-experts model on the CUDA build goes in `[[models]]` with its own `binary_path`.
Get the CUDA build of llama.cpp, and copy `ggml-vulkan.dll` from the Vulkan build of the same
release into its folder, so that one program lists `CUDA0` and the Vulkan cards. Pair `CUDA0` with
the *other* card (`Vulkan1`), never with `Vulkan0`, which is the same NVIDIA card:

```toml
[[models]]
name         = "Qwen4-35B-A3B"
path         = "/path/to/Qwen4-35B-A3B-UD-Q6_K-00001-of-00002.gguf"
mmproj_path  = "/path/to/mmproj-F16.gguf"     # image input
binary_path  = "/path/to/cuda-build/llama-server"
context_size = 196608
devices      = ["CUDA0", "Vulkan1"]
tensor_split = [1.0, 2.6]
ubatch_size  = 1024
[models.load]
chat_template_kwargs = { reasoning_effort = "low" }
temperature          = 1.0
top_p                = 0.95
top_k                = 20
min_p                = 0.0
```

A model that should stay on the Arc card alone, such as Inkling, uses `devices = ["Vulkan1"]`
and `ubatch_size = 256`. A request that names a model starts it (see
[Dynamic Model Selection](#dynamic-model-selection)).

## Speculative Decoding

Off in the default setup, because it did not pay. On dense Qwen3.8-27B at 128K it sped short
replies up by half (20.6 to 31.1 tok/s) but slowed long-prompt reading by a sixth and left no
memory at 256K, so it is only a 128K profile there. On Glimmer the DFlash drafter gave +29% on
average but was slower on one of four prompts, and more draft tokens did not help. On the
mixture-of-experts Qwen4, with only 3B active, it was slower throughout:

**Qwen4-35B-A3B, 11 December 2026** (both cards, 192K, b12995, six short replies and one
cold 64K prompt per run; drafting length 2 or 3, `--spec-draft-p-min 0.75`). Unsloth
published an updated MTP layer on 7 December, as built-in weights and as a separate 2 GB
file loaded with `-md`. The files here are from 4 December, so they hold the earlier layer.

| Run | Short replies (tok/s) | Drafts accepted | 64K prompt read (tok/s) | Reply after 64K (tok/s) |
|-----|----------------------|-----------------|-------------------------|-------------------------|
| No drafting, first and last | 65.8 and 49.0 | | 2070 and 2173 | 53.6 and 54.8 |
| Built-in layer, length 2 | 60.7 | 87% | 1736 | 44.7 |
| Separate updated file, length 2 | 45.2 | 83% | 1743 | 45.0 |
| Built-in layer, length 3 | 40.1 | 85% | 1747 | 42.4 |
| Separate updated file, length 3 | 43.7 | 79% | 1746 | 47.7 |

Drafting did not help: with only 3B parameters active the model is already fast, and
checking drafts costs more than it saves. Reading the long prompt was about 18% slower,
and replies after it about 15% slower. The updated layer was no better than the built-in
one here (its gains in Unsloth's benchmark came from a B200 GPU). The two no-drafting
runs differ by a third, so small differences in the short-reply column are noise.
Drafting stays off. Qwen3.8-27B's November numbers are in [docs/model-results.md](docs/model-results.md); the DFlash drafter for Glimmer is in [docs/optimization-history.md](docs/optimization-history.md).

## License

MIT
