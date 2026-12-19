"""Speak one line with Qwen3-TTS (Apache-2.0): design a voice from a description, or speak in
a saved reference voice.

    python -I qwen_tts.py --request <request.json> --model-dir <folder> --output <out.wav>

The request is a UTF-8 JSON file, so that no text has to pass through a command line:

    {"mode": "design", "description": "...", "text": "...", "language": "Spanish", "seed": 1}
    {"mode": "clone", "ref_audio": "voice.wav", "ref_text": "...", "text": "...",
     "language": "English"}

`--model-dir` holds `voicedesign-1.7b` and `base-1.7b`. `design` uses the first and `clone`
the second. Runs on the first GPU, in bfloat16, and writes a mono WAV. Needs `qwen-tts`.
Nothing is downloaded, and no saved Hugging Face token is used.
"""

import argparse
import json
import os
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_IMPLICIT_TOKEN"] = "1"

import soundfile  # noqa: E402
import torch  # noqa: E402
from qwen_tts import Qwen3TTSModel  # noqa: E402

DESIGN_MODEL = "voicedesign-1.7b"
CLONE_MODEL = "base-1.7b"


def load(folder: Path) -> Qwen3TTSModel:
    return Qwen3TTSModel.from_pretrained(
        str(folder), device_map="cuda:0", dtype=torch.bfloat16, attn_implementation="sdpa"
    )


def design(request: dict, model_dir: Path):
    model = load(model_dir / DESIGN_MODEL)
    return model.generate_voice_design(
        text=request["text"], language=request["language"], instruct=request["description"]
    )


def clone(request: dict, model_dir: Path):
    model = load(model_dir / CLONE_MODEL)
    prompt = model.create_voice_clone_prompt(
        ref_audio=request["ref_audio"], ref_text=request["ref_text"], x_vector_only_mode=False
    )
    return model.generate_voice_clone(
        text=request["text"], language=request["language"], voice_clone_prompt=prompt
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--request", type=Path, required=True)
    parser.add_argument("--model-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    request = json.loads(args.request.read_text(encoding="utf-8"))
    if request.get("seed") is not None:
        torch.manual_seed(int(request["seed"]))
    speak = {"design": design, "clone": clone}[request["mode"]]
    waves, rate = speak(request, args.model_dir)
    soundfile.write(str(args.output), waves[0], rate)


if __name__ == "__main__":
    main()
