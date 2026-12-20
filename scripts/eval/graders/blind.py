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


def copy_cases(out: Path, sources: Sequence[Path], jobs: Sequence[str], run: int = 1) -> dict[str, str]:
    """Shuffled copies of one run of each job case from every source's models.

    Writes `<out>/<job>-<case>-<letter>.md` and the key. Used for replies that only
    reading can grade, such as a plan or a scene. `out` must be new."""
    groups: dict[str, list[Path]] = {}
    for source in sources:
        for job in jobs:
            for reply in sorted(source.glob(f"*/{job}/*.{run}.reply.md")):
                case = reply.name.removesuffix(f".{run}.reply.md")
                groups.setdefault(f"{job}-{case}", []).append(reply)
    if not groups:
        raise ValueError("no job replies found")
    if any(len(found) > len(string.ascii_uppercase) for found in groups.values()):
        raise ValueError("too many replies for one blind folder")
    out.mkdir()
    key = {}
    for group, found in groups.items():
        secrets.SystemRandom().shuffle(found)
        for letter, reply in zip(string.ascii_uppercase, found):
            name = f"{group}-{letter}.md"
            (out / name).write_bytes(reply.read_bytes())
            key[name] = reply.parents[1].name
    out.with_name(f"{out.name}.key.json").write_text(json.dumps(key, indent=2),
                                                     encoding="utf-8")
    return key


def copy_pages(out: Path, sources: Sequence[Path], pages: Sequence[str]) -> dict[str, str]:
    """Shuffled copies of each model's generated page and its desktop and phone
    screenshots, as `<out>/<page>-<letter>/`. Run `pages check` first. `out` must be new."""
    groups: dict[str, list[Path]] = {}
    for source in sources:
        for page in pages:
            for html in sorted(source.glob(f"*/{page}/index.html")):
                groups.setdefault(page, []).append(html.parent)
    if not groups:
        raise ValueError("no generated pages found")
    if any(len(found) > len(string.ascii_uppercase) for found in groups.values()):
        raise ValueError("too many pages for one blind folder")
    out.mkdir()
    key = {}
    for page, found in groups.items():
        secrets.SystemRandom().shuffle(found)
        for letter, folder in zip(string.ascii_uppercase, found):
            target = out / f"{page}-{letter}"
            target.mkdir()
            for name in ("index.html", "desktop-1.png", "desktop-2.png", "phone-1.png"):
                if (folder / name).exists():
                    (target / name).write_bytes((folder / name).read_bytes())
            key[target.name] = folder.parents[0].name
    out.with_name(f"{out.name}.key.json").write_text(json.dumps(key, indent=2),
                                                     encoding="utf-8")
    return key


def copy_images(out: Path, sources: Sequence[Path], prompts: Sequence[str]) -> dict[str, str]:
    """Shuffled copies of each model's picture for each prompt, as `<out>/<prompt>-<letter>/
    image.png`, and the key in `<out>.key.json`. `out` must be new."""
    groups: dict[str, list[Path]] = {}
    for source in sources:
        for prompt in prompts:
            for picture in sorted(source.glob(f"*/{prompt}/image.png")):
                groups.setdefault(prompt, []).append(picture)
    if not groups:
        raise ValueError("no pictures found")
    if any(len(found) > len(string.ascii_uppercase) for found in groups.values()):
        raise ValueError("too many pictures for one blind folder")
    out.mkdir()
    key = {}
    for prompt, found in groups.items():
        secrets.SystemRandom().shuffle(found)
        for letter, picture in zip(string.ascii_uppercase, found):
            target = out / f"{prompt}-{letter}"
            target.mkdir()
            (target / "image.png").write_bytes(picture.read_bytes())
            key[target.name] = picture.parents[1].name
    out.with_name(f"{out.name}.key.json").write_text(json.dumps(key, indent=2),
                                                     encoding="utf-8")
    return key
