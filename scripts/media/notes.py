"""Music to notes, and notes to music.

    python -I notes.py transcribe --input <track.wav> --part <melody|bass|all> --out <notes.json> --midi <notes.mid>
    python -I notes.py render --request <request.json> --soundfont <file.sf2> --out <notes.wav>

`transcribe` listens with Basic Pitch and writes the notes twice: as JSON and as a MIDI file.

`render` plays notes with a SoundFont. The request is
`{"rate": ..., "frames": ..., "bank": ..., "program": ..., "notes": [{"start", "end", "pitch", "velocity"}]}`,
and the result is a 16-bit stereo WAV of exactly `frames` samples per channel. `bank` is 0 for
the General MIDI instruments and 128 for the drum kits, whose `program` is the kit number and
whose pitches name drums (36 is the bass drum, 38 the snare). `bank` may be left out (0).

Both run on the CPU. Needs `basic-pitch` with `onnxruntime`, `pretty_midi`, `tinysoundfont` and
`soundfile`.
"""

import argparse
import json
import logging
import os
import tempfile
from pathlib import Path

# librosa compiles with numba, which wants somewhere to cache: the job's own temp folder.
os.environ.setdefault("NUMBA_CACHE_DIR", str(Path(tempfile.gettempdir()) / "inferix-numba"))
# Basic Pitch warns about each runtime it could use and is not.
logging.disable(logging.WARNING)

# The frequencies listened for, in Hz, and whether only one note may sound at a time.
PARTS = {
    "melody": (100.0, 2100.0, True),
    "bass": (30.0, 400.0, True),
    "all": (None, None, False),
}
SHORTEST_NOTE_MS = 120


def one_at_a_time(notes: list[dict]) -> list[dict]:
    """A single line out of `notes`: the loudest wins an overlap, and none rings into the next."""
    kept: list[dict] = []
    for note in sorted(notes, key=lambda n: -n["velocity"]):
        length = note["end"] - note["start"]
        overlaps = (min(note["end"], k["end"]) - max(note["start"], k["start"]) for k in kept)
        if all(overlap < 0.5 * length for overlap in overlaps):
            kept.append(note)
    kept.sort(key=lambda n: n["start"])
    for note, following in zip(kept, kept[1:]):
        note["end"] = min(note["end"], following["start"])
    return [n for n in kept if n["end"] > n["start"]]


def transcribe(args: argparse.Namespace) -> None:
    import pretty_midi
    from basic_pitch import ICASSP_2022_MODEL_PATH
    from basic_pitch.inference import predict

    low, high, single = PARTS[args.part]
    events = predict(
        args.input,
        ICASSP_2022_MODEL_PATH,
        minimum_frequency=low,
        maximum_frequency=high,
        minimum_note_length=SHORTEST_NOTE_MS,
    )[2]
    notes = [
        {
            "start": round(float(start), 3),
            "end": round(float(end), 3),
            "pitch": int(pitch),
            "velocity": max(1, min(127, round(float(loudness) * 127))),
        }
        for start, end, pitch, loudness, _ in events
    ]
    notes = one_at_a_time(notes) if single else notes
    notes.sort(key=lambda n: (n["start"], n["pitch"]))

    # Written from the same list, so that the file and the JSON say the same thing.
    midi = pretty_midi.PrettyMIDI()
    instrument = pretty_midi.Instrument(program=32 if args.part == "bass" else 0)
    instrument.notes = [
        pretty_midi.Note(n["velocity"], n["pitch"], n["start"], n["end"]) for n in notes
    ]
    midi.instruments.append(instrument)
    midi.write(str(args.midi))
    args.out.write_text(json.dumps(notes), encoding="utf-8")


def render(args: argparse.Namespace) -> None:
    import numpy
    import soundfile
    import tinysoundfont

    request = json.loads(args.request.read_text(encoding="utf-8"))
    rate, frames = request["rate"], request["frames"]
    synth = tinysoundfont.Synth(samplerate=rate)
    synth.program_select(
        0, synth.sfload(str(args.soundfont)), request.get("bank", 0), request["program"]
    )

    # At one moment, notes that end are released before notes that begin are struck.
    events = []
    for note in request["notes"]:
        events.append((int(note["start"] * rate), 1, note["pitch"], note["velocity"]))
        events.append((int(note["end"] * rate), 0, note["pitch"], 0))
    events.sort()

    audio = numpy.zeros((frames, 2), dtype=numpy.float32)
    now = 0
    for at, struck, pitch, velocity in events + [(frames, None, 0, 0)]:
        at = min(at, frames)
        if at > now:
            block = numpy.frombuffer(bytes(synth.generate(at - now)), dtype=numpy.float32)
            audio[now:at] = block.reshape(-1, 2)
            now = at
        if struck == 1:
            synth.noteon(0, pitch, velocity)
        elif struck == 0:
            synth.noteoff(0, pitch)

    peak = float(numpy.abs(audio).max()) if frames else 0.0
    if peak > 0.99:
        audio *= 0.99 / peak
    soundfile.write(args.out, audio, rate, format="WAV", subtype="PCM_16")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True)
    listen = commands.add_parser("transcribe")
    listen.add_argument("--input", type=Path, required=True)
    listen.add_argument("--part", choices=sorted(PARTS), required=True)
    listen.add_argument("--out", type=Path, required=True)
    listen.add_argument("--midi", type=Path, required=True)
    listen.set_defaults(run=transcribe)
    play = commands.add_parser("render")
    play.add_argument("--request", type=Path, required=True)
    play.add_argument("--soundfont", type=Path, required=True)
    play.add_argument("--out", type=Path, required=True)
    play.set_defaults(run=render)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
