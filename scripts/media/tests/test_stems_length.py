"""`stems.py` gives stems exactly as long as the track, whatever its number of samples.

Needs `demucs`, `julius`, `soundfile` and `torch` (the stems environment has them); skipped
without. The separation itself is stood in for, so no weights are read.
    python -m unittest discover -s scripts/media/tests
"""
import importlib.util
import unittest
from pathlib import Path
from unittest import mock

SCRIPT = Path(__file__).resolve().parent.parent / "stems.py"
RATE = 48000
# Going to 44.1 kHz and back, this many samples can only come out as one fewer.
AWKWARD = 11_140_388


def libraries_present() -> bool:
    try:
        import demucs  # noqa: F401
        import julius  # noqa: F401
        import soundfile  # noqa: F401
        import torch  # noqa: F401
    except ImportError:
        return False
    return True


def load_script():
    spec = importlib.util.spec_from_file_location("stems_script", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Model:
    samplerate = 44100


@unittest.skipUnless(libraries_present(), "the stems libraries are not installed")
class StemsLength(unittest.TestCase):
    def split_of(self, samples: int):
        import torch

        stems = load_script()
        four = lambda model, mix, **_: mix[:, None].expand(-1, 4, -1, -1).clone()
        with mock.patch.object(stems, "apply_model", four):
            return stems.split(Model(), torch.ones(1, samples), RATE)

    def test_stems_are_as_long_as_the_track(self):
        for samples in (AWKWARD, 48_000, 48_001):
            with self.subTest(samples=samples):
                self.assertEqual(self.split_of(samples).shape, (4, 1, samples))


if __name__ == "__main__":
    unittest.main()
