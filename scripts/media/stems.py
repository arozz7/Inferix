"""Split a piece of music into vocals, drums, bass and everything else, with Demucs.

    python -I stems.py --input <track.wav> --out-dir <folder> [--threads <n>]

Writes `vocals.wav`, `drums.wav`, `bass.wav` and `other.wav` into the folder: 16-bit, at the
input's sample rate and exactly as long as the input, so that they play in step with it and
with each other. Runs on the CPU. Needs `demucs` and `soundfile`.

The weights are read from the Hugging Face cache that `HF_HOME` names. Nothing is downloaded,
and no saved Hugging Face token is used.
"""

import argparse
import os
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_IMPLICIT_TOKEN"] = "1"

import julius  # noqa: E402
import soundfile  # noqa: E402
import torch  # noqa: E402
from demucs.apply import apply_model  # noqa: E402
from demucs.pretrained import get_model  # noqa: E402

MODEL = "htdemucs"
# The largest sample a 16-bit file holds, with a little to spare.
CEILING = 0.999


def split(model, wave: torch.Tensor, rate: int) -> torch.Tensor:
    """The stems of `wave` (channels, samples), at the same rate and length."""
    at_model_rate = julius.resample_frac(wave, rate, model.samplerate)
    reference = at_model_rate.mean(0)
    mean, spread = reference.mean(), reference.std() + 1e-8
    normalized = (at_model_rate - mean) / spread
    with torch.inference_mode():
        stems = apply_model(model, normalized[None], device="cpu", split=True, overlap=0.25)[0]
    stems = stems * spread + mean
    return at_length(
        julius.resample_frac(stems, model.samplerate, rate, full=True), wave.shape[-1]
    )


def at_length(wave: torch.Tensor, length: int) -> torch.Tensor:
    """`wave` cut or padded to `length` samples.

    Going to the model's rate and back can end a sample short of the input, and `julius`
    refuses to be asked for more than it has.
    """
    short = max(0, length - wave.shape[-1])
    return torch.nn.functional.pad(wave[..., :length], (0, short))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--threads", type=int, default=0)
    args = parser.parse_args()
    if args.threads > 0:
        torch.set_num_threads(args.threads)

    samples, rate = soundfile.read(args.input, dtype="float32", always_2d=True)
    model = get_model(MODEL).eval()
    stems = split(model, torch.from_numpy(samples.T.copy()), rate)

    # One gain for all four: turning down only the loud one would change the mix.
    peak = float(stems.abs().max())
    if peak > CEILING:
        stems *= CEILING / peak
    for name, stem in zip(model.sources, stems):
        soundfile.write(args.out_dir / f"{name}.wav", stem.T.numpy(), rate, subtype="PCM_16")


if __name__ == "__main__":
    main()
