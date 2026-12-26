"""Sound effects for Inferix: a text-to-audio model behind a small HTTP server.

Inferix starts this when a sound effect is asked for and stops it to give the GPU back.
The model is loaded before the server listens, so "ready" means it can make a clip.

    python sfx_worker.py --engine stable --model-dir <folder> --port 7435
    python sfx_worker.py --engine moss --model-dir <folder> --code-dir <MOSS-TTS clone> --port 7435

GET /health            -> 200 {"status": "ok"}
POST /generate (JSON)  -> 200 audio/wav with the seed used in X-Seed, or an error as
                          {"error": {"message": ...}}
    prompt, negative_prompt, duration_seconds, steps, seed

Engines live in sfx_stable.py and sfx_moss.py; this file knows nothing about either.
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
# A clip whose loudest sample is below this is silence (-60 dBFS). MOSS's silent clips have
# a peak of about 1.5e-4: a few steps of 16-bit noise, not exact zeros.
SILENT_PEAK = 1e-3
# How often a silent clip is made again before giving up.
ATTEMPTS = 3


def stage(text: str) -> None:
    """Say which step of loading has begun. Inferix logs lines marked `[load]`, so a load
    that runs past its time limit shows where it was."""
    print(f"[load] {text}", flush=True)


class BadRequest(ValueError):
    """The request cannot be served as sent."""


class SilentClip(RuntimeError):
    """Every try produced silence."""


def parse_request(body: bytes, max_seconds: float = MAX_SECONDS) -> dict:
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
    if not MIN_SECONDS <= seconds <= max_seconds:
        raise BadRequest(f"duration_seconds must be from {MIN_SECONDS} to {max_seconds}")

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
    """Makes clips one at a time with `render(request, attempt)`, which returns samples
    (frames by channels, floats from -1 to 1). A silent clip is made again with the next
    seed; `attempt` tells the engine it is a retry, so that it can change more than the seed."""

    def __init__(self, render, rate: int, max_seconds: float = MAX_SECONDS):
        self.render = render
        self.rate = rate
        self.max_seconds = max_seconds
        self.turn = threading.Lock()

    def make(self, body: bytes) -> tuple[bytes, int]:
        """The clip as WAV bytes, and the seed that made it."""
        request = parse_request(body, self.max_seconds)
        with self.turn:
            for attempt in range(ATTEMPTS):
                tried = {**request, "seed": request["seed"] + attempt}
                samples = self.render(tried, attempt)
                if abs(samples).max() >= SILENT_PEAK:
                    return encode_wav(samples, self.rate), tried["seed"]
                print(f"WARN silent clip with seed {tried['seed']}", file=sys.stderr, flush=True)
        raise SilentClip(f"the model made silent audio {ATTEMPTS} times; try another prompt or seed")


def make_handler(maker: SoundMaker):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, format, *args):  # noqa: A002 - the name is the base class's
            pass

        def reply(self, status: int, content_type: str, payload: bytes, seed: int | None = None):
            self.send_response(status)
            self.send_header("Content-Type", content_type)
            if seed is not None:
                self.send_header("X-Seed", str(seed))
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
                sound, seed = maker.make(self.rfile.read(length))
            except BadRequest as error:
                return self.fail(400, str(error))
            except Exception as error:  # the model can fail in many ways; say how
                print(f"ERROR {type(error).__name__}: {error}", file=sys.stderr, flush=True)
                return self.fail(500, f"{type(error).__name__}: {error}")
            self.reply(200, "audio/wav", sound, seed)

    return Handler


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", choices=["stable", "moss"], default="stable")
    parser.add_argument("--model-dir", required=True)
    parser.add_argument("--code-dir", help="the MOSS-TTS clone (moss engine)")
    parser.add_argument("--latent-margin", type=float, default=4.0, help="seconds (moss engine)")
    parser.add_argument("--port", type=int, default=7435)
    args = parser.parse_args()

    stage(f"starting the {args.engine} engine")
    if args.engine == "moss":
        import sfx_moss

        maker = sfx_moss.load(args.model_dir, args.code_dir, args.latent_margin)
    else:
        import sfx_stable

        maker = sfx_stable.load(args.model_dir)
    stage("ready")
    server = ThreadingHTTPServer(("127.0.0.1", args.port), make_handler(maker))
    print(f"listening on 127.0.0.1:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
