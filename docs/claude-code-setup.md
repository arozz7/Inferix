# Claude Code Setup Guide

How to configure Claude Code and OpenAI-compatible clients to use Inferix as a
local inference backend.

## Prerequisites

1. Inferix server running: `.un.ps1` (see the README)
2. Verify it's up: `curl http://127.0.0.1:7432/health`

## Claude Code

Claude Code uses the Anthropic API, which Inferix serves at `/v1/messages`.
**This setup has not been tested with Claude Code yet.** The variable names come
from [Claude Code's documentation](https://code.claude.com/docs/en/llm-gateway-connect).

Set the variables in the PowerShell window you start Claude Code from. Only that
session then uses the local model. (Putting them in your user `settings.json`
would redirect every session.)

```powershell
$env:ANTHROPIC_BASE_URL   = "http://127.0.0.1:7432"   # no /v1
# Inferix does not check this, but Claude Code needs a credential to be set.
$env:ANTHROPIC_AUTH_TOKEN = "local"

# Use the loaded model for everything, including background work and subagents.
# The `id` of the model marked "active": true in GET /v1/models (a request for another name
# switches models, which takes a minute or more).
$model = "Muse-Glimmer-1.5-30B"
$env:ANTHROPIC_MODEL                = $model
$env:ANTHROPIC_DEFAULT_OPUS_MODEL   = $model
$env:ANTHROPIC_DEFAULT_SONNET_MODEL = $model
$env:ANTHROPIC_DEFAULT_HAIKU_MODEL  = $model
$env:CLAUDE_CODE_SUBAGENT_MODEL     = $model

# Match the model's context_size, or Claude Code assumes a much larger window.
$env:CLAUDE_CODE_MAX_CONTEXT_TOKENS = "196608"
# Reading a long prompt for the first time can take over 8 minutes.
$env:CLAUDE_STREAM_IDLE_TIMEOUT_MS  = "900000"

claude
```

- A model name that matches another `[[models]]` entry makes Inferix switch
  models, so keep all five names the same.
- With `--parallel 1`, requests are answered one at a time; background and
  subagent requests wait their turn.
- `/v1/messages/count_tokens` is not served. Claude Code then estimates context
  use.
- Claude Code turns Remote Control off when the base URL is not Anthropic's.

## Other clients

Clients that use the OpenAI API take `http://127.0.0.1:7432/v1` as the base URL.
Any API key works.

## Available Endpoints

| Endpoint | Method | Description |
|----------|--------|-------------|
| `/v1/messages` | POST | Anthropic chat (streaming + non-streaming) |
| `/v1/chat/completions` | POST | OpenAI chat (streaming + non-streaming) |
| `/v1/models` | GET | List loaded models |
| `/health` | GET | Server status |

## Changing the Model

The model is set in `config.toml`:
```toml
[model]
model_path = "C:/llama/Models/unsloth/Qwen3.5-35B-A3B-GGUF/Qwen3.5-35B-A3B-UD-IQ3_XXS.gguf"
```

Restart the server after changing the model. The model name in the API response
corresponds to the GGUF filename without extension.

## Adjusting KV Cache Types

In `config.toml`:
```toml
[kv_cache]
type_k   = "f16"
type_v   = "f16"
strategy = "llama_native"
```

Restart required after changes.

## Context Size

Default is 8,192 tokens. Increase in `config.toml`:
```toml
[model]
context_size = 32768   # 32k — safe for most use cases with 4-bit KV cache
# context_size = 131072  # 128k — needs monitoring of VRAM
```

Watch `/health` VRAM figures when increasing context size.
