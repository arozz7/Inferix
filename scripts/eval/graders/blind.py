"""Copies of the replies that are graded by reading, under shuffled names.

Writes `<out>/<prompt>-<letter>.md` and the key to `<out>.key.json`. Open the key only
after the copies are scored.
"""
from __future__ import annotations

import json
import secrets
import string
from collections.abc import Sequence
from pathlib import Path

PROMPTS = ("debug", "ambiguity")


def copy(out: Path, sources: Sequence[Path]) -> dict[str, str]:
    """Copy every source folder's replies and return the key. `out` must be new."""
    replies: dict[str, list[Path]] = {}
    for prompt in PROMPTS:
        replies[prompt] = []
        for source in sources:
            found = sorted(source.glob(f"*/{prompt}.reply.md"))
            if not found:
                raise ValueError(f"no {prompt} replies in {source}")
            replies[prompt] += found
        if len(replies[prompt]) > len(string.ascii_uppercase):
            raise ValueError("too many replies for one blind folder")
    out.mkdir()
    key = {}
    for prompt, found in replies.items():
        secrets.SystemRandom().shuffle(found)
        for letter, reply in zip(string.ascii_uppercase, found):
            name = f"{prompt}-{letter}.md"
            (out / name).write_bytes(reply.read_bytes())
            key[name] = reply.parent.name
    out.with_name(f"{out.name}.key.json").write_text(json.dumps(key, indent=2),
                                                     encoding="utf-8")
    return key
