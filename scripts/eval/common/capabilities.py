"""Turn curated capability notes into `capability-profiles.json` and a readable page.

The notes say, for each thing Inferix can do (`image.edit`, `speech.read-aloud` and so on),
which models to use, best first, with the licence category, the measured time and what the
choice rests on. Order in the notes is the rank. Nothing here reads results folders: the
owner's blind picks are written into the notes with their basis, so a reader can see what
each ranking rests on.
"""
from __future__ import annotations

import re
from collections.abc import Mapping
from typing import Any

SCHEMA = 1

# One vocabulary for apps; order is the order of the generated page.
VOCABULARY = (
    "image.generate", "image.edit", "image.text", "image.tileable", "image.style",
    "image.upscale", "image.reflection-removal", "image.background-removal", "image.segment",
    "video.generate", "video.upscale",
    "speech.read-aloud", "speech.voice-design",
    "audio.sound-effect", "audio.music", "audio.stems", "audio.notes",
    "mesh.generate", "mesh.check",
    "image.similarity",
)

LICENCES = ("commercial", "conditional", "research-personal", "unknown")

_LOCAL_PATH = re.compile(r"(?<![A-Za-z])[A-Za-z]:[\\/]|/home/|/Users/")


class CapabilityError(ValueError):
    """The notes cannot be turned into a capability file."""


def _strings(value: Any):
    if isinstance(value, str):
        yield value
    elif isinstance(value, Mapping):
        for item in value.values():
            yield from _strings(item)
    elif isinstance(value, (list, tuple)):
        for item in value:
            yield from _strings(item)


def _candidate(capability: str, rank: int, raw: Mapping[str, Any]) -> dict[str, Any]:
    where = f"{capability} candidate {rank}"
    for field in ("model", "licence", "basis"):
        if not raw.get(field):
            raise CapabilityError(f"{where} has no {field}")
    if raw["licence"] not in LICENCES:
        raise CapabilityError(
            f"{where}: licence {raw['licence']!r} is not one of {', '.join(LICENCES)}")
    if any(_LOCAL_PATH.search(text) for text in _strings(raw)):
        raise CapabilityError(f"{where} contains a local path")
    out: dict[str, Any] = {"rank": rank, "model": raw["model"], "licence": raw["licence"],
                           "basis": raw["basis"]}
    for field in ("seconds", "settings", "strengths", "caveats"):
        if raw.get(field) not in (None, [], {}):
            out[field] = raw[field]
    return out


def build(notes: Mapping[str, Any], generated: str) -> dict[str, Any]:
    """The capability file. Raises `CapabilityError` for anything outside the vocabulary,
    the licence categories, or the rules (a basis, no repeats, no local paths)."""
    capabilities: dict[str, Any] = {}
    for name, entry in notes.get("capability", {}).items():
        if name not in VOCABULARY:
            raise CapabilityError(f"{name} is not in the vocabulary: {', '.join(VOCABULARY)}")
        raw = entry.get("candidates") or []
        if not raw:
            raise CapabilityError(f"{name} has no candidates")
        models = [c.get("model") for c in raw]
        repeated = sorted({m for m in models if models.count(m) > 1})
        if repeated:
            raise CapabilityError(f"{name} lists {repeated[0]} twice")
        if any(_LOCAL_PATH.search(text) for text in _strings(entry.get("description", ""))):
            raise CapabilityError(f"{name} description contains a local path")
        capabilities[name] = {
            "description": entry.get("description", ""),
            "candidates": [_candidate(name, i, c) for i, c in enumerate(raw, 1)],
        }
    ordered = {n: capabilities[n] for n in VOCABULARY if n in capabilities}
    return {"schema": SCHEMA, "generated": generated, "capabilities": ordered}


def _time(candidate: Mapping[str, Any]) -> str:
    seconds = candidate.get("seconds")
    return "not measured" if seconds is None else f"{seconds:g} s"


def _notes(candidate: Mapping[str, Any]) -> str:
    parts = [*candidate.get("strengths", []), *[f"caveat: {c}" for c in candidate.get("caveats", [])]]
    return "; ".join(parts)


def render(data: Mapping[str, Any]) -> str:
    """The page `docs/what-to-use.md`: one table per capability, best first."""
    lines = [
        "# What to use",
        "",
        f"Generated {data['generated']} from measured results; do not edit by hand. The same data",
        "is served by `GET /v1/capabilities` and `GET /v1/recommend`. Order is rank: the first",
        "row is the first choice. Time is seconds for one standard job after the model is loaded.",
        "Licence: `commercial`, `conditional` (commercial with a condition such as a revenue cap),",
        "`research-personal` (not for commercial use) or `unknown`.",
        "",
    ]
    for name, entry in data["capabilities"].items():
        lines += [f"## {name}", "", entry["description"], "",
                  "| # | Model | Licence | Time | Basis | Notes |", "|---|---|---|---|---|---|"]
        for c in entry["candidates"]:
            lines.append(f"| {c['rank']} | {c['model']} | {c['licence']} | {_time(c)} | "
                         f"{c['basis']} | {_notes(c)} |")
        settings = [f"{c['model']}: " + ", ".join(f"{k} {v}" for k, v in c["settings"].items())
                    for c in entry["candidates"] if "settings" in c]
        if settings:
            lines += ["", "Settings tested: " + "; ".join(settings) + "."]
        lines.append("")
    return "\n".join(lines)
