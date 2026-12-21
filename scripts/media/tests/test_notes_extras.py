"""Pitch bends and MIDI files in `notes.py`.

The pure functions need nothing. Playing bends needs `tinysoundfont`, `numpy` and `soundfile` and
a SoundFont in INFERIX_TEST_SOUNDFONT; reading a MIDI file needs `pretty_midi`. Without them those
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

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import notes  # noqa: E402

SOUNDFONT = os.environ.get("INFERIX_TEST_SOUNDFONT")
SCRIPT = Path(notes.__file__).resolve()
RATE = 48000


def importable(*names: str) -> bool:
    try:
        for name in names:
            __import__(name)
    except ImportError:
        return False
    return True


class BendsTest(unittest.TestCase):
    def test_a_bend_is_in_semitones_and_only_kept_when_it_can_be_heard(self) -> None:
        self.assertEqual(notes.bends_of([0, 3, 6]), [0.0, 1.0, 2.0])
        self.assertIsNone(notes.bends_of([0, 1, -1, 0]))  # a third of a semitone is noise
        self.assertIsNone(notes.bends_of(None))
        self.assertIsNone(notes.bends_of([4]))

    def test_a_note_with_another_sounding_over_it_has_no_bends(self) -> None:
        a = {"start": 0.0, "end": 1.0}
        b = {"start": 0.5, "end": 1.5}
        c = {"start": 1.5, "end": 2.0}
        self.assertFalse(notes.alone(a, [a, b, c]))
        self.assertTrue(notes.alone(c, [a, b, c]))  # b ends as c begins

    def test_a_note_cut_short_keeps_the_start_of_its_bends(self) -> None:
        long = {"start": 0.0, "end": 2.0, "pitch": 60, "velocity": 100, "bends": [0.0, 0.5, 1.0, 1.5]}
        next_ = {"start": 1.2, "end": 3.0, "pitch": 62, "velocity": 50}
        kept = notes.one_at_a_time([long, next_])
        self.assertEqual(kept[0]["end"], 1.2)
        self.assertEqual(kept[0]["bends"], [0.0, 0.5])

    def test_the_pitch_wheel_is_centred_for_no_bend(self) -> None:
        self.assertEqual(notes.wheel(0.0), 8192)
        self.assertEqual(notes.wheel(notes.BEND_REACH), 16383)
        self.assertEqual(notes.wheel(-100.0), 1)  # limited to the reach


@unittest.skipUnless(
    SOUNDFONT and Path(SOUNDFONT).is_file() and importable("numpy", "soundfile", "tinysoundfont"),
    "needs INFERIX_TEST_SOUNDFONT and tinysoundfont, numpy and soundfile",
)
class PlayedBendsTest(unittest.TestCase):
    def play(self, note: dict):
        import soundfile

        request = {"rate": RATE, "frames": 2 * RATE, "tracks": [{"bank": 0, "program": 56, "notes": [note]}]}
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "r.json").write_text(json.dumps(request), encoding="utf-8")
            subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "render", "--request", str(folder / "r.json"),
                 "--soundfont", SOUNDFONT, "--out", str(folder / "o.wav")],
                check=True, capture_output=True,
            )
            audio, _ = soundfile.read(folder / "o.wav")
        return audio[:, 0]

    @staticmethod
    def pitch(audio, start: float, end: float) -> float:
        import numpy

        piece = audio[int(start * RATE) : int(end * RATE)] * numpy.hanning(int((end - start) * RATE))
        spectrum = numpy.abs(numpy.fft.rfft(piece, n=RATE * 4))
        # The fundamental: the loudest of the frequencies below the second harmonic.
        low, high = 4 * 380, 4 * 600
        return (low + float(numpy.argmax(spectrum[low:high]))) / 4.0

    def test_a_bent_note_rises_by_the_bend_and_a_plain_one_does_not(self) -> None:
        note = {"start": 0.1, "end": 1.6, "pitch": 69, "velocity": 100}
        plain = self.play(note)
        bent = self.play({**note, "bends": [0.0, 0.5, 1.0, 1.5, 2.0]})

        self.assertAlmostEqual(self.pitch(plain, 1.3, 1.55), 440.0, delta=8)
        # Two semitones up from A4 is B4, 493.9 Hz.
        self.assertAlmostEqual(self.pitch(bent, 1.4, 1.55), 489.0, delta=20)
        self.assertAlmostEqual(self.pitch(bent, 0.15, 0.3), 440.0, delta=12)

    def test_the_next_note_starts_in_tune_after_a_bent_one(self) -> None:
        first = {"start": 0.1, "end": 0.8, "pitch": 69, "velocity": 100, "bends": [0.0, 2.0]}
        second = {"start": 0.9, "end": 1.7, "pitch": 69, "velocity": 100}
        import soundfile

        request = {"rate": RATE, "frames": 2 * RATE,
                   "tracks": [{"bank": 0, "program": 56, "notes": [first, second]}]}
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "r.json").write_text(json.dumps(request), encoding="utf-8")
            subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "render", "--request", str(folder / "r.json"),
                 "--soundfont", SOUNDFONT, "--out", str(folder / "o.wav")],
                check=True, capture_output=True,
            )
            audio, _ = soundfile.read(folder / "o.wav")
        self.assertAlmostEqual(self.pitch(audio[:, 0], 1.3, 1.6), 440.0, delta=8)


@unittest.skipUnless(importable("pretty_midi"), "needs pretty_midi")
class MidiFileTest(unittest.TestCase):
    def read(self, build) -> list[dict]:
        import pretty_midi

        midi = pretty_midi.PrettyMIDI(initial_tempo=120)
        build(midi, pretty_midi)
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            midi.write(str(folder / "in.mid"))
            subprocess.run(
                [sys.executable, "-I", str(SCRIPT), "midi", "--input", str(folder / "in.mid"),
                 "--out", str(folder / "out.json")],
                check=True, capture_output=True,
            )
            return json.loads((folder / "out.json").read_text(encoding="utf-8"))

    def test_instruments_and_drums_come_out_as_tracks_in_seconds(self) -> None:
        def build(midi, pm):
            bass = pm.Instrument(program=33)
            bass.notes.append(pm.Note(90, 40, 0.5, 1.0))
            drums = pm.Instrument(program=0, is_drum=True)
            drums.notes += [pm.Note(100, 36, 0.0, 0.1), pm.Note(100, 20, 0.2, 0.3)]  # 20 is no drum
            midi.instruments += [bass, drums]

        tracks = self.read(build)

        self.assertEqual([t["instrument"] for t in tracks], ["33", "drums"])
        self.assertEqual(tracks[0]["notes"], [{"start": 0.5, "end": 1.0, "pitch": 40, "velocity": 90}])
        self.assertEqual([n["pitch"] for n in tracks[1]["notes"]], [36])

    def test_a_part_with_no_notes_is_left_out(self) -> None:
        tracks = self.read(lambda midi, pm: midi.instruments.append(pm.Instrument(program=0)))
        self.assertEqual(tracks, [])


if __name__ == "__main__":
    unittest.main()
