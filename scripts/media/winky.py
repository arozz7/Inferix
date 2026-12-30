"""Enlarge one picture four times with WinkyUpscaler 2, on the processor, offline.

WinkyUpscaler 2 (Apache-2.0) has a "fast" and a "detailed" model, each a small convolutional
network whose weights are in its own checkout.

Usage: winky.py --code-dir DIR --input FILE --output FILE --model fast|detailed

DIR is a checkout of zyromay/WinkyUpscaler-2, with `upscale.py`, `winkynet.py` and
`weights/`. Nothing is fetched.
"""
import argparse
import sys
from pathlib import Path


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--code-dir", type=Path, required=True)
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--model", choices=("fast", "detailed"), required=True)
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    # Python runs isolated (-I), so the checkout has to be named for its modules to be found.
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(args.code_dir))
    import numpy as np
    import upscale as winky
    from PIL import Image

    picture = np.array(Image.open(args.input).convert("RGB"))
    network = winky.load(args.model, "cpu")
    Image.fromarray(winky.upscale(network, picture, "cpu")).save(args.output)


if __name__ == "__main__":
    main()
