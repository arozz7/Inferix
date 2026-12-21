"""Music to notes, and notes to music.

    python -I notes.py transcribe --input <track.wav> --part <melody|bass|all> --out <notes.json> --midi <notes.mid>
    python -I notes.py render --request <request.json> --soundfont <file.sf2> --out <notes.wav>
    python -I notes.py midi --input <song.mid> --out <tracks.json>

`transcribe` listens with Basic Pitch and writes the notes twice: as JSON and as a MIDI file. The
JSON is `{"notes": [...], "tempo": {...} or null}`; a note may carry `bends`: the pitch in
semitones (up or down from the note) at evenly spaced moments from its start to its end, when it
bends enough to hear and nothing else sounds with it; the tempo is an estimate (librosa) of the
beats per minute, the beats and the first beat of each bar, in seconds, and is null when the
recording is too short or has no clear beat.

`render` plays notes with a SoundFont. The request is
`{"rate": ..., "frames": ..., "tracks": [{"bank": ..., "program": ..., "notes": [{"start", "end", "pitch", "velocity", "bends"}]}]}`
(up to 16 tracks, each on a channel of its own), and the result is a 16-bit stereo WAV of
exactly `frames` samples per channel. `bank` is 0 for the General MIDI instruments and 128 for
the drum kits, whose `program` is the kit number and whose pitches name drums (36 is the bass
drum, 38 the snare). `bank` may be left out (0). A request may also be one instrument without
`tracks`: `{"rate", "frames", "bank", "program", "notes"}`. `bends` is optional and, as in
`transcribe`, is semitones at evenly spaced moments over the note.

`midi` reads a MIDI file as `[{"instrument": ..., "notes": [...]}]`, the `tracks` of a request.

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
# Basic Pitch measures bends in thirds of a semitone; smaller ones are noise, not music.
BEND_UNIT = 3.0
AUDIBLE_BEND = 0.5
# The pitch wheel of a synth channel reaches this far, in semitones, either way.
BEND_REACH = 12.0
# The General MIDI drums.
DRUM_PITCHES = range(27, 88)
# Shorter recordings, in seconds, have too few beats to say a tempo.
MIN_TEMPO_SECONDS = 4.0
BEATS_PER_BAR = 4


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
        shortened = min(note["end"], following["start"])
        if "bends" in note and shortened < note["end"]:
            share = max(0.0, (shortened - note["start"]) / (note["end"] - note["start"]))
            note["bends"] = note["bends"][: max(1, round(len(note["bends"]) * share))]
        note["end"] = shortened
    return [n for n in kept if n["end"] > n["start"]]


def bends_of(raw) -> list[float] | None:
    """The bends of a note, in semitones, or None when there is nothing to hear."""
    if raw is None or len(raw) < 2:
        return None
    semitones = [round(float(b) / BEND_UNIT, 2) for b in raw]
    return semitones if max(abs(b) for b in semitones) >= AUDIBLE_BEND else None


def alone(note: dict, notes: list[dict]) -> bool:
    """Whether nothing else sounds while `note` does: a channel has one pitch wheel."""
    return not any(
        other is not note and other["start"] < note["end"] and other["end"] > note["start"]
        for other in notes
    )


def estimate_tempo(path) -> dict | None:
    """The beats per minute, the beat times and the bar lines of a recording, or None.

    The tempo is the mean spacing of the beats (the tracker places beats on whole analysis
    frames, which makes any single gap up to 2% off). The bar lines are a guess: bars are taken as
    four beats, and the first beat of a bar is the one of the four positions that is loudest on
    average.
    """
    import librosa
    import numpy

    audio, rate = librosa.load(str(path), sr=22050, mono=True)
    if len(audio) < MIN_TEMPO_SECONDS * rate or float(numpy.abs(audio).max()) < 1e-4:
        return None
    onsets = librosa.onset.onset_strength(y=audio, sr=rate)
    _, frames = librosa.beat.beat_track(onset_envelope=onsets, sr=rate)
    if len(frames) < 2 * BEATS_PER_BAR:
        return None
    beats = librosa.frames_to_time(frames, sr=rate)
    bpm = 60.0 * (len(beats) - 1) / float(beats[-1] - beats[0])
    loudness = librosa.feature.rms(y=audio)[0]
    # The attack of a beat falls within a few frames after the beat the tracker marks.
    strength = numpy.array([loudness[f : f + 5].max() for f in frames])
    phase = max(range(BEATS_PER_BAR), key=lambda p: float(strength[p::BEATS_PER_BAR].mean()))
    return {
        "bpm": round(bpm, 1),
        "beats_per_bar": BEATS_PER_BAR,
        "beats": [round(float(b), 3) for b in beats],
        "downbeats": [round(float(b), 3) for b in beats[phase::BEATS_PER_BAR]],
        "estimated": True,
    }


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
    for note, event in zip(notes, events):
        bends = bends_of(event[4])
        if bends:
            note["bends"] = bends
    notes = one_at_a_time(notes) if single else notes
    notes.sort(key=lambda n: (n["start"], n["pitch"]))
    for note in notes:
        if "bends" in note and not alone(note, notes):
            del note["bends"]

    # Written from the same list, so that the file and the JSON say the same thing.
    midi = pretty_midi.PrettyMIDI()
    instrument = pretty_midi.Instrument(program=32 if args.part == "bass" else 0)
    instrument.notes = [
        pretty_midi.Note(n["velocity"], n["pitch"], n["start"], n["end"]) for n in notes
    ]
    midi.instruments.append(instrument)
    midi.write(str(args.midi))
    try:
        tempo = estimate_tempo(args.input)
    except Exception:  # the notes are the answer; a tempo that cannot be found is not fatal
        tempo = None
    args.out.write_text(json.dumps({"notes": notes, "tempo": tempo}), encoding="utf-8")


def wheel(semitones: float) -> int:
    """The pitch wheel position (0 to 16383, 8192 in the middle) for a bend in semitones."""
    position = 8192 + round(max(-BEND_REACH, min(BEND_REACH, semitones)) / BEND_REACH * 8191)
    return max(0, min(16383, position))


def midi_to_tracks(args: argparse.Namespace) -> None:
    """Write the instruments of a MIDI file as `[{"instrument": ..., "notes": [...]}]`.

    Times are seconds, with the file's tempo changes applied. A drum part is `drums`, any other
    part its program number. Drum notes outside the General MIDI drum map are left out.
    """
    import pretty_midi

    midi = pretty_midi.PrettyMIDI(str(args.input))
    tracks = []
    for part in midi.instruments:
        notes = [
            {
                "start": round(float(n.start), 3),
                "end": round(float(n.end), 3),
                "pitch": int(n.pitch),
                "velocity": max(1, min(127, int(n.velocity))),
            }
            for n in sorted(part.notes, key=lambda n: (n.start, n.pitch))
            if n.end > n.start and (not part.is_drum or n.pitch in DRUM_PITCHES)
        ]
        if notes:
            instrument = "drums" if part.is_drum else str(part.program)
            tracks.append({"instrument": instrument, "notes": notes})
    args.out.write_text(json.dumps(tracks), encoding="utf-8")


def render(args: argparse.Namespace) -> None:
    import numpy
    import soundfile
    import tinysoundfont

    request = json.loads(args.request.read_text(encoding="utf-8"))
    rate, frames = request["rate"], request["frames"]
    tracks = request.get("tracks") or [request]
    synth = tinysoundfont.Synth(samplerate=rate)
    font = synth.sfload(str(args.soundfont))
    for channel, track in enumerate(tracks):
        synth.program_select(channel, font, track.get("bank", 0), track["program"])
        synth.pitchbend_range(channel, BEND_REACH)

    # At one moment, notes that end are released first, then the pitch wheel is set, then notes
    # begin: a bent note starts at its first bend, and the wheel is centred when it has ended.
    # The running count keeps what happens at the same moment in the order it was written.
    events = []
    for channel, track in enumerate(tracks):
        for note in sorted(track["notes"], key=lambda n: n["start"]):
            start, end = int(note["start"] * rate), int(note["end"] * rate)
            bends = note.get("bends") or []
            for index, semitones in enumerate(bends):
                at = start + (end - start) * index // max(1, len(bends) - 1)
                events.append((at, 1, len(events), channel, wheel(semitones), 0))
            events.append((start, 2, len(events), channel, note["pitch"], note["velocity"]))
            events.append((end, 0, len(events), channel, note["pitch"], 0))
            if bends:
                events.append((end, 1, len(events), channel, wheel(0.0), 0))
    events.sort()

    audio = numpy.zeros((frames, 2), dtype=numpy.float32)
    now = 0
    for at, kind, _, channel, value, velocity in events + [(frames, 3, 0, 0, 0, 0)]:
        at = min(at, frames)
        if at > now:
            block = numpy.frombuffer(bytes(synth.generate(at - now)), dtype=numpy.float32)
            audio[now:at] = block.reshape(-1, 2)
            now = at
        if kind == 2:
            synth.noteon(channel, value, velocity)
        elif kind == 0:
            synth.noteoff(channel, value)
        elif kind == 1:
            synth.pitchbend(channel, value)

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
    read = commands.add_parser("midi")
    read.add_argument("--input", type=Path, required=True)
    read.add_argument("--out", type=Path, required=True)
    read.set_defaults(run=midi_to_tracks)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
