"""Measure how alike pictures look, with DINOv3, on the CPU.

    python -I similarity.py --model <model.onnx> <reference> <candidate> [<candidate> ...]

Prints a JSON list with one number per candidate: the cosine similarity of its DINOv3
embedding and the reference's, from -1 to 1. Pictures are PNG, JPEG or WebP, whatever their
names. Needs `onnxruntime`, `numpy` and `pillow`. Inferix runs this once for each request.
"""

import argparse
import json
from pathlib import Path

import numpy as np
import onnxruntime as ort
from PIL import Image

# As in the model's preprocessor_config.json.
SIDE = 224
MEAN = np.array([0.485, 0.456, 0.406], dtype=np.float32)
STD = np.array([0.229, 0.224, 0.225], dtype=np.float32)


def pixels(path: Path) -> np.ndarray:
    """The picture as the model reads it: on white, in a square, so nothing is squashed."""
    with Image.open(path) as source:
        picture = source.convert("RGBA")
    side = max(picture.size)
    square = Image.new("RGBA", (side, side), "white")
    square.alpha_composite(picture, ((side - picture.width) // 2, (side - picture.height) // 2))
    small = square.convert("RGB").resize((SIDE, SIDE), Image.BILINEAR)
    values = (np.asarray(small, dtype=np.float32) / 255 - MEAN) / STD
    return values.transpose(2, 0, 1)[None]


def embedding(session: ort.InferenceSession, path: Path) -> np.ndarray:
    feed = {session.get_inputs()[0].name: pixels(path)}
    vector = session.run(["pooler_output"], feed)[0][0]
    return vector / np.linalg.norm(vector)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", required=True)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidates", type=Path, nargs="+")
    args = parser.parse_args()

    session = ort.InferenceSession(args.model, providers=["CPUExecutionProvider"])
    reference = embedding(session, args.reference)
    # One picture at a time, so that a batch of photographs is never all in memory.
    scores = [float(reference @ embedding(session, path)) for path in args.candidates]
    print(json.dumps(scores))


if __name__ == "__main__":
    main()
