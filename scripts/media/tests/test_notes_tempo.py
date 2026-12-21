"""`notes.py` estimates a tempo, beats and bar lines (downbeats) for a recording.

Needs `librosa`, `numpy` and `soundfile` (the notes environment has them); skipped without.
    python -m unittest discover -s scripts/media/tests
"""
import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "notes.py"
RATE = 22050


def libraries_present() -> bool:
    try:
        import librosa  # noqa: F401
        import numpy  # noqa: F401
        import soundfile  # noqa: F401
    except ImportError:
        return False
    return True


def load_script():
    spec = importlib.util.spec_from_file_location("notes_script", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def click_track(bpm: float, seconds: float, beats_per_bar: int = 4, first_bar_beat: int = 0):
    """Clicks on every beat; the first beat of each bar is louder and lower."""
    import numpy

    audio = numpy.zeros(int(seconds * RATE), dtype=numpy.float32)
    interval = 60.0 / bpm
    beat = 0
    while True:
        at = 0.25 + beat * interval
        if at + 0.1 > seconds:
            break
        accent = (beat - first_bar_beat) % beats_per_bar == 0
        freq, level = (440.0, 0.9) if accent else (1200.0, 0.4)
        n = int(0.05 * RATE)
        t = numpy.arange(n) / RATE
        audio[int(at * RATE): int(at * RATE) + n] += (
            level * numpy.sin(2 * numpy.pi * freq * t) * numpy.exp(-t * 60)
        ).astype(numpy.float32)
        beat += 1
    return audio, [0.25 + b * interval for b in range(beat)]


@unittest.skipUnless(libraries_present(), "needs librosa, numpy and soundfile")
class TempoTest(unittest.TestCase):
    def estimate(self, audio):
        import soundfile

        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "clicks.wav"
            soundfile.write(path, audio, RATE)
            return load_script().estimate_tempo(path)

    def test_a_steady_beat_gives_its_tempo(self) -> None:
        audio, _ = click_track(120.0, 20.0)

        tempo = self.estimate(audio)

        self.assertAlmostEqual(tempo["bpm"], 120.0, delta=2.0)
        self.assertEqual(tempo["beats_per_bar"], 4)
        self.assertTrue(tempo["estimated"])

    def test_the_beats_land_on_the_clicks(self) -> None:
        audio, clicks = click_track(100.0, 20.0)

        tempo = self.estimate(audio)

        for beat in tempo["beats"][2:-2]:
            nearest = min(abs(beat - click) for click in clicks)
            self.assertLess(nearest, 0.06, f"beat at {beat}")

    def test_the_bar_lines_follow_the_accented_beat(self) -> None:
        # The accent is on beat 2 of the clicks, so the bars begin there.
        audio, clicks = click_track(120.0, 24.0, first_bar_beat=2)
        accents = clicks[2::4]

        tempo = self.estimate(audio)

        self.assertGreater(len(tempo["downbeats"]), 3)
        for bar in tempo["downbeats"]:
            self.assertLess(min(abs(bar - a) for a in accents), 0.06, f"bar at {bar}")

    def test_the_bars_are_four_beats_apart(self) -> None:
        audio, _ = click_track(120.0, 24.0)

        tempo = self.estimate(audio)

        gaps = [b - a for a, b in zip(tempo["downbeats"], tempo["downbeats"][1:])]
        for gap in gaps:
            self.assertAlmostEqual(gap, 2.0, delta=0.1)

    def test_silence_and_very_short_recordings_have_no_tempo(self) -> None:
        import numpy

        self.assertIsNone(self.estimate(numpy.zeros(RATE * 10, dtype=numpy.float32)))
        self.assertIsNone(self.estimate(numpy.zeros(RATE // 2, dtype=numpy.float32)))


if __name__ == "__main__":
    unittest.main()
