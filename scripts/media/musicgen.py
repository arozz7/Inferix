"""Make one piece of music with MusicGen.

    python -I musicgen.py --model-dir <folder> --request <request.json> --out <track.wav>

The request is `{"prompt": ..., "duration_seconds": ..., "seed": ...}`. Needs CUDA `torch`,
`transformers` and `soundfile`. Inferix runs this once for each track, so that the GPU
memory is free again as soon as the track is written.

MusicGen's weights are licensed CC BY-NC 4.0: not for commercial use.
"""

import argparse
import json
from pathlib import Path

import soundfile
import torch
from transformers import AutoProcessor, MusicgenForConditionalGeneration

# MusicGen writes its audio as this many steps a second.
STEPS_PER_SECOND = 50
# The last steps of a generation are lost to the delay between its codebooks.
EXTRA_STEPS = 4
GUIDANCE = 3.0


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model-dir", required=True)
    parser.add_argument("--request", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    request = json.loads(args.request.read_text(encoding="utf-8"))

    processor = AutoProcessor.from_pretrained(args.model_dir, local_files_only=True)
    model = MusicgenForConditionalGeneration.from_pretrained(
        args.model_dir, dtype=torch.float16, local_files_only=True
    ).to("cuda")

    torch.manual_seed(request["seed"])
    inputs = processor(text=[request["prompt"]], padding=True, return_tensors="pt").to("cuda")
    steps = int(request["duration_seconds"] * STEPS_PER_SECOND) + EXTRA_STEPS
    with torch.inference_mode():
        audio = model.generate(
            **inputs, do_sample=True, guidance_scale=GUIDANCE, max_new_tokens=steps
        )
    samples = audio[0].float().cpu().numpy().T
    peak = max(float(abs(samples).max()), 1.0)
    rate = model.config.audio_encoder.sampling_rate
    soundfile.write(args.out, samples / peak, rate, format="WAV", subtype="PCM_16")


if __name__ == "__main__":
    main()
