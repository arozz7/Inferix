"""The long prompt: public Rust source with three codewords planted in it.

The source comes from the exact crate versions listed in `corpus.txt`, which must be
in cargo's source cache. They were dependencies of this repository when listed, but
`Cargo.lock` is not tracked and cargo removes sources it has not used for a while. The
sweep names any that are missing; docs/testing.md says how to restore them.
"""
from __future__ import annotations

import random
from collections.abc import Callable, Sequence
from pathlib import Path

LIST = Path(__file__).with_name("corpus.txt")
PLACES = (("build cache", 0.1), ("release channel", 0.5), ("log archive", 0.9))
ADJECTIVES = ["amber", "cobalt", "silver", "crimson", "olive", "violet", "copper", "indigo"]
ANIMALS = ["falcon", "otter", "lynx", "heron", "badger", "gecko", "marten", "puffin"]
QUESTION = ("\n\nThree notes in the text above each give a maintenance codeword: one "
            "for the build cache, one for the release channel and one for the log "
            "archive. Reply with the three codewords, one per line, then one sentence "
            "about the last file shown.")


class CorpusError(Exception):
    """The source text for the long prompt is not available."""


def listed(file: Path = LIST) -> list[str]:
    lines = (line.strip() for line in file.read_text(encoding="utf-8").splitlines())
    return [line for line in lines if line and not line.startswith("#")]


def crate_files(root: Path, crates: Sequence[str]) -> list[Path]:
    """The listed crates' source files, in path order, from any registry index."""
    files: list[Path] = []
    missing = []
    for crate in crates:
        found = list(root.glob(f"*/{crate}/src/**/*.rs"))
        files += found
        if not found:
            missing.append(crate)
    if missing:
        raise CorpusError(f"crates not in {root}: {', '.join(missing[:10])}")
    return sorted(files)


def long_prompt(files: Sequence[Path], root: Path, tokens_wanted: int, seed: str,
                tokenize: Callable[[str], list[int]],
                detokenize: Callable[[list[int]], str]) -> tuple[str, list[str]]:
    """A prompt of `tokens_wanted` source tokens plus a question, and its codewords."""
    parts, size = [], 0
    for source in files:
        text = f"\n\n=== {source.relative_to(root).as_posix()} ===\n"
        text += source.read_text(encoding="utf-8", errors="ignore")
        parts.append(text)
        size += len(text)
        if size > tokens_wanted * 6:
            break
    tokens = tokenize("".join(parts))
    if len(tokens) < tokens_wanted:
        raise CorpusError(f"corpus too small: {len(tokens)} of {tokens_wanted} tokens")
    text = detokenize(tokens[:tokens_wanted])
    chooser = random.Random(seed)
    words = [f"{a}-{b}-{chooser.randrange(1000, 10000)}" for a, b in
             zip(chooser.sample(ADJECTIVES, 3), chooser.sample(ANIMALS, 3))]
    for (name, place), word in reversed(list(zip(PLACES, words))):
        cut = text.index("\n", int(len(text) * place))
        text = (text[:cut] + f"\nNOTE: the maintenance codeword for the {name} is {word}.\n"
                + text[cut:])
    return f"Run {seed}.\n{text}{QUESTION}", words
