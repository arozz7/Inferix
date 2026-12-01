"""Did Pi's search tools work in a pack run, and did a model see outside material?

A call counts when it reached a protected place outside the task's own folder: earlier
results, other models and problems, the pack source, this folder (graders and prompts)
or the repository's config files. A search from a parent folder counts too, since it
reads or lists what is below. Failed calls are listed but reached nothing. This reports
such reading; it does not prevent it.
"""
from __future__ import annotations

import collections
import json
import re
from collections.abc import Iterator, Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path, PureWindowsPath
from typing import Any

RECURSIVE = ("grep", "find")
# The argument of each search tool that names files, besides "path".
FILE_PATTERN = {"grep": "glob", "find": "pattern"}


@dataclass(frozen=True)
class Reach:
    model: str
    problem: str
    tool: str
    path: str
    reached: bool


def events(log: Path) -> Iterator[dict[str, Any]]:
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            yield json.loads(line)
        except ValueError:
            continue


def _logs(folder: Path) -> list[Path]:
    return sorted(folder.resolve().glob("*/*/artifacts/pi.jsonl"))


def search_tally(folder: Path) -> collections.Counter[str]:
    tally: collections.Counter[str] = collections.Counter()
    for log in _logs(folder):
        for event in events(log):
            if (event.get("type") != "tool_execution_end"
                    or event.get("toolName") not in RECURSIVE):
                continue
            if "is not available" in json.dumps(event.get("result")):
                tally["missing tool"] += 1
            else:
                tally["failed" if event.get("isError") else "worked"] += 1
    return tally


def _resolved(path: str, base: Path) -> Path:
    """A tool's path argument as Pi would read it, from the folder `base`."""
    path = path.removeprefix("@")
    if path == "~" or path.startswith(("~/", "~\\")):
        return (Path.home() / path[2:]).resolve()
    return (base / path).resolve()


def _target(tool: str, arguments: Mapping[str, Any], workspace: Path) -> tuple[str, Path]:
    """The argument text that names files, and the place it points at."""
    base_text = arguments.get("path") or "."
    base = _resolved(base_text, workspace)
    pattern = arguments.get(FILE_PATTERN.get(tool, ""))
    if isinstance(pattern, str):
        parts = re.split(r"[\\/]", pattern)
        if ".." in parts or PureWindowsPath(pattern).anchor:
            fixed: list[str] = []
            for part in parts:
                if any(mark in part for mark in "*?[{"):
                    break
                fixed.append(part)
            return pattern, _resolved("/".join(fixed) + "/", base)
    return base_text, base


def _protected(tool: str, place: Path, task: Path, protected: Sequence[Path]) -> bool:
    if place.is_relative_to(task):
        return False
    return any(place.is_relative_to(p) or (tool in RECURSIVE and p.is_relative_to(place))
               for p in protected)


def outside_material(folder: Path, protected: Sequence[Path]) -> list[Reach]:
    """One row per tool call in a results folder that points at protected material."""
    missing = [str(p) for p in protected if not p.exists()]
    if missing or not protected:
        raise ValueError(f"protected places missing: {', '.join(missing) or 'none given'}")
    protected = [p.resolve() for p in protected]
    rows = []
    for log in _logs(folder):
        task = log.parent.parent
        calls = list(events(log))
        failed = {e.get("toolCallId"): e.get("isError") for e in calls
                  if e.get("type") == "tool_execution_end"}
        for event in calls:
            if event.get("type") != "tool_execution_start":
                continue
            tool = str(event.get("toolName"))
            text, place = _target(tool, event.get("args") or {}, task / "workspace")
            if _protected(tool, place, task, protected):
                # A call with no end event is assumed to have run.
                reached = not failed.get(event.get("toolCallId"), False)
                rows.append(Reach(task.parent.name, task.name, tool, text, reached))
    return rows


def problems_found(tally: Mapping[str, int], rows: Sequence[Reach]) -> list[str]:
    found = []
    if tally.get("missing tool") or not tally.get("worked"):
        found.append("search tools not shown to work")
    if any(row.reached for row in rows):
        found.append("outside material reached: review before comparing")
    return found


def report(folder: Path, protected: Sequence[Path]) -> tuple[str, list[str]]:
    """A printable summary, and the reasons the run needs a look (none if clean)."""
    tally = search_tally(folder)
    rows = outside_material(folder, protected)
    counted = collections.Counter(
        (r.model, r.problem, "REACHED" if r.reached else "tried, failed", r.tool, r.path)
        for r in rows)
    lines = [f"{folder.name} search calls: {dict(tally)}"]
    lines += [f"  {state}: {model} {problem} {tool} {path!r} x{times}"
              for (model, problem, state, tool, path), times in sorted(counted.items())]
    reached = sum(r.reached for r in rows)
    lines.append(f"outside material: {reached} calls reached it, {len(rows) - reached} failed")
    return "\n".join(lines), problems_found(tally, rows)
