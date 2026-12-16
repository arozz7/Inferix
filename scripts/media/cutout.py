"""Remove the background of one picture, on the CPU.

Reads a PNG, JPEG or WebP picture on stdin and writes a PNG with transparency on stdout.
Needs `onnxruntime`, `numpy` and `pillow`, and a BiRefNet-lite model in ONNX format.
Inferix runs this once for each picture:  python -I cutout.py --model <file.onnx>
"""

import argparse
import io
import sys

import numpy as np
import onnxruntime as ort
from PIL import Image

# The size the model was trained at, and the usual ImageNet normalisation.
SIDE = 1024
MEAN = np.array([0.485, 0.456, 0.406], dtype=np.float32)
STD = np.array([0.229, 0.224, 0.225], dtype=np.float32)


def foreground(session: ort.InferenceSession, picture: Image.Image) -> Image.Image:
    """How much each pixel belongs to the subject, as a greyscale picture."""
    pixels = picture.resize((SIDE, SIDE), Image.BILINEAR)
    values = (np.asarray(pixels, dtype=np.float32) / 255 - MEAN) / STD
    batch = values.transpose(2, 0, 1)[None]
    result = session.run(None, {session.get_inputs()[0].name: batch})[-1]
    mask = np.squeeze(result).astype(np.float32)
    if mask.min() < 0 or mask.max() > 1:  # logits
        mask = 1 / (1 + np.exp(-mask))
    grey = Image.fromarray((mask * 255).astype(np.uint8))
    return grey.resize(picture.size, Image.BILINEAR)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", required=True)
    model = parser.parse_args().model

    source = Image.open(io.BytesIO(sys.stdin.buffer.read())).convert("RGBA")
    session = ort.InferenceSession(model, providers=["CPUExecutionProvider"])
    alpha = foreground(session, source.convert("RGB"))
    # What was transparent already stays transparent.
    kept = np.minimum(np.asarray(alpha), np.asarray(source.getchannel("A")))

    # A new picture from the pixels alone, so that no metadata comes along.
    cut = Image.fromarray(np.dstack([np.asarray(source.convert("RGB")), kept]))
    out = io.BytesIO()
    cut.save(out, format="PNG")
    sys.stdout.buffer.write(out.getvalue())


if __name__ == "__main__":
    main()
