"""Sound effects for Inferix: Stable Audio Open behind a small HTTP server.

Inferix starts this when a sound effect is asked for and stops it to give the GPU back.
The model is loaded before the server listens, so "ready" means it can make a clip.

    python sfx_worker.py --model-dir <folder> --port 7435

GET /health            -> 200 {"status": "ok"}
POST /generate (JSON)  -> 200 audio/wav, or an error as {"error": {"message": ...}}
    prompt, negative_prompt, duration_seconds, steps, seed
"""

import argparse
import io
import json
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MAX_PROMPT = 500
MIN_SECONDS = 0.5
MAX_SECONDS = 47.0
MAX_STEPS = 500


class BadRequest(ValueError):
    """The request cannot be served as sent."""


def parse_request(body: bytes) -> dict:
    """The request's settings, checked, with defaults filled in."""
    try:
        data = json.loads(body)
    except ValueError as error:
        raise BadRequest(f"invalid JSON: {error}") from error
    if not isinstance(data, dict):
        raise BadRequest("the request must be a JSON object")

    prompt = data.get("prompt")
    if not isinstance(prompt, str) or not prompt.strip():
        raise BadRequest("prompt is required")
    negative = data.get("negative_prompt", "")
    if not isinstance(negative, str):
        raise BadRequest("negative_prompt must be text")
    if len(prompt) > MAX_PROMPT or len(negative) > MAX_PROMPT:
        raise BadRequest(f"prompts must be at most {MAX_PROMPT} characters")

    seconds = data.get("duration_seconds", 5.0)
    if isinstance(seconds, bool) or not isinstance(seconds, (int, float)):
        raise BadRequest("duration_seconds must be a number")
    if not MIN_SECONDS <= seconds <= MAX_SECONDS:
        raise BadRequest(f"duration_seconds must be from {MIN_SECONDS} to {MAX_SECONDS}")

    steps = data.get("steps", 100)
    if isinstance(steps, bool) or not isinstance(steps, int) or not 1 <= steps <= MAX_STEPS:
        raise BadRequest(f"steps must be a whole number from 1 to {MAX_STEPS}")
    seed = data.get("seed", 0)
    if isinstance(seed, bool) or not isinstance(seed, int) or seed < 0:
        raise BadRequest("seed must be a whole number, 0 or more")

    return {
        "prompt": prompt,
        "negative_prompt": negative,
        "duration_seconds": float(seconds),
        "steps": steps,
        "seed": seed,
    }


def encode_wav(samples, rate: int) -> bytes:
    """`samples` (frames by channels, floats from -1 to 1) as a 16-bit WAV file."""
    import numpy
    import soundfile

    out = io.BytesIO()
    soundfile.write(out, numpy.clip(samples, -1.0, 1.0), rate, format="WAV", subtype="PCM_16")
    return out.getvalue()


class SoundMaker:
    """Makes clips one at a time with `render`, which turns a request into samples."""

    def __init__(self, render, rate: int):
        self.render = render
        self.rate = rate
        self.turn = threading.Lock()

    def make(self, body: bytes) -> bytes:
        request = parse_request(body)
        with self.turn:
            return encode_wav(self.render(request), self.rate)


def load_model(model_dir: str) -> SoundMaker:
    """Load Stable Audio Open onto the GPU."""
    import torch
    from diffusers import StableAudioPipeline

    pipe = StableAudioPipeline.from_pretrained(model_dir, torch_dtype=torch.float16).to("cuda")

    def render(request: dict):
        generator = torch.Generator("cuda").manual_seed(request["seed"])
        audio = pipe(
            request["prompt"],
            negative_prompt=request["negative_prompt"] or None,
            num_inference_steps=request["steps"],
            audio_end_in_s=request["duration_seconds"],
            num_waveforms_per_prompt=1,
            generator=generator,
        ).audios
        return audio[0].T.float().cpu().numpy()

    return SoundMaker(render, int(pipe.vae.sampling_rate))


def make_handler(maker: SoundMaker):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):  # noqa: A002 - the name is the base class's
            pass

        def reply(self, status: int, content_type: str, payload: bytes):
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def fail(self, status: int, message: str):
            body = json.dumps({"error": {"message": message}}).encode()
            self.reply(status, "application/json", body)

        def do_GET(self):  # noqa: N802 - the name is the base class's
            if self.path == "/health":
                self.reply(200, "application/json", b'{"status": "ok"}')
            else:
                self.fail(404, "not found")

        def do_POST(self):  # noqa: N802 - the name is the base class's
            if self.path != "/generate":
                return self.fail(404, "not found")
            length = int(self.headers.get("Content-Length", 0))
            try:
                sound = maker.make(self.rfile.read(length))
            except BadRequest as error:
                return self.fail(400, str(error))
            except Exception as error:  # the model can fail in many ways; say how
                print(f"ERROR {type(error).__name__}: {error}", file=sys.stderr, flush=True)
                return self.fail(500, f"{type(error).__name__}: {error}")
            self.reply(200, "audio/wav", sound)

    return Handler


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model-dir", required=True)
    parser.add_argument("--port", type=int, default=7435)
    args = parser.parse_args()

    print("loading Stable Audio Open", flush=True)
    maker = load_model(args.model_dir)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), make_handler(maker))
    print(f"listening on 127.0.0.1:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
