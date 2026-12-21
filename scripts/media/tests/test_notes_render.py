"""`notes.py render` plays drum kits (bank 128) as well as instruments (bank 0).

Needs `tinysoundfont`, `numpy` and `soundfile`, and a SoundFont that holds a drum kit (such as
GeneralUser GS) named in the environment variable INFERIX_TEST_SOUNDFONT. Without them the
tests are skipped. Run with the notes environment's Python:

    INFERIX_TEST_SOUNDFONT=path/to/GeneralUser-GS.sf2 python -m unittest discover -s scripts/media/tests
"""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SOUNDFONT = os.environ.get("INFERIX_TEST_SOUNDFONT")
SCRIPT = Path(__file__).resolve().parent.parent / "notes.py"
RATE = 48000


def libraries_present() -> bool:
    try:
        import numpy  # noqa: F401
        import soundfile  # noqa: F401
        import tinysoundfont  # noqa: F401
    except ImportError:
        return False
    return True


@unittest.skipUnless(
    SOUNDFONT and Path(SOUNDFONT).is_file() and libraries_present(),
    "needs INFERIX_TEST_SOUNDFONT and tinysoundfont, numpy and soundfile",
)
class RenderTest(unittest.TestCase):
    def render(self, notes: list[dict], program: int, bank: int | None = None, seconds: float = 2.0):
        request = {"rate": RATE, "frames": int(seconds * RATE), "program": program, "notes": notes}
        if bank is not None:
            request["bank"] = bank
        return self.play(request)

    def play(self, request: dict):
        import soundfile

        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "request.json").write_text(json.dumps(request), encoding="utf-8")
            subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "render", "--request", str(folder / "request.json"),
                 "--soundfont", SOUNDFONT, "--out", str(folder / "out.wav")],
                check=True, capture_output=True,
            )
            audio, rate = soundfile.read(folder / "out.wav")
        self.assertEqual(rate, RATE)
        return audio

    @staticmethod
    def hit(pitch: int, start: float = 0.1) -> dict:
        return {"start": start, "end": start + 0.3, "pitch": pitch, "velocity": 110}

    def test_the_result_has_exactly_the_frames_asked_for(self) -> None:
        audio = self.render([self.hit(36)], 0, bank=128)

        self.assertEqual(audio.shape, (2 * RATE, 2))

    def test_a_drum_kit_makes_sound_and_is_not_the_piano_at_the_same_pitch(self) -> None:
        drums = self.render([self.hit(36), self.hit(38, 0.6)], 0, bank=128)
        piano = self.render([self.hit(36), self.hit(38, 0.6)], 0, bank=0)

        self.assertGreater(abs(drums).max(), 0.1)
        self.assertGreater(abs(drums - piano).max(), 0.1)

    def test_a_missing_bank_is_the_instruments(self) -> None:
        implicit = self.render([self.hit(60)], 0)
        explicit = self.render([self.hit(60)], 0, bank=0)

        self.assertEqual(implicit.tolist(), explicit.tolist())

    def test_the_bass_drum_and_the_snare_are_different_sounds(self) -> None:
        kick = self.render([self.hit(36)], 0, bank=128)
        snare = self.render([self.hit(38)], 0, bank=128)

        self.assertGreater(abs(kick - snare).max(), 0.1)

    def test_another_kit_sounds_different_from_the_standard_one(self) -> None:
        standard = self.render([self.hit(38)], 0, bank=128)
        power = self.render([self.hit(38)], 16, bank=128)

        self.assertGreater(abs(standard - power).max(), 0.05)

    def test_notes_over_nothing_still_give_a_whole_length_of_audio(self) -> None:
        audio = self.render([], 0, bank=128, seconds=1.0)

        self.assertEqual(audio.shape, (RATE, 2))
        self.assertEqual(float(abs(audio).max()), 0.0)

    def test_several_tracks_are_mixed_and_each_keeps_its_own_instrument(self) -> None:
        bass = {"bank": 0, "program": 32, "notes": [self.hit(40)]}
        kit = {"bank": 128, "program": 0, "notes": [self.hit(38, 0.6)]}
        together = self.play({"rate": RATE, "frames": 2 * RATE, "tracks": [bass, kit]})
        alone_bass = self.play({"rate": RATE, "frames": 2 * RATE, "tracks": [bass]})
        alone_kit = self.play({"rate": RATE, "frames": 2 * RATE, "tracks": [kit]})

        self.assertEqual(together.shape, (2 * RATE, 2))
        # Before the snare the mix is the bass, and after the bass has died away the snare.
        before = slice(0, int(0.55 * RATE))
        self.assertLess(abs(together[before] - alone_bass[before]).max(), 1e-3)
        self.assertGreater(abs(together[int(0.6 * RATE):]).max(), 0.05)
        self.assertGreater(abs(alone_kit).max(), 0.05)

    def test_one_track_sounds_the_same_as_the_single_instrument_form(self) -> None:
        notes = [self.hit(60)]
        single = self.render(notes, 0)
        tracks = self.play(
            {"rate": RATE, "frames": 2 * RATE, "tracks": [{"bank": 0, "program": 0, "notes": notes}]}
        )

        self.assertEqual(single.tolist(), tracks.tolist())


if __name__ == "__main__":
    unittest.main()
