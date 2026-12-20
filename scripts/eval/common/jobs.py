"""Jobs: groups of cases that each test one thing a model might be used for.

A job file in `prompts/jobs/` names the job and the role it supports, then lists cases in
two batches (A and B, with different material). `tally` and `report` turn the rows a run
wrote into pass rates per job and batch, balanced accuracy for yes/no jobs, and the roles
each model looks fit for.
"""
from __future__ import annotations

import json
import statistics
import tomllib
from collections import defaultdict
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from common.results import Results
from graders import job_checks

BATCHES = ("A", "B")
GOOD_RATE = 0.8        # a batch is good when this share of runs passes
UNSTABLE_GAP = 0.3     # batches this far apart mean the result is not settled


@dataclass(frozen=True)
class Case:
    id: str
    batch: str
    messages: tuple[dict[str, Any], ...]   # system and fixed history
    turns: tuple[str, ...]                 # user turns; replies fill in between
    checks: tuple[Mapping[str, Any], ...]
    tools: tuple[dict[str, Any], ...] = ()
    label: bool | None = None              # yes/no cases: is the true answer "yes"
    max_tokens: int = 8192


@dataclass(frozen=True)
class Job:
    name: str
    role: str
    about: str
    cases: tuple[Case, ...] = field(default_factory=tuple)


def _case(raw: Mapping[str, Any], job: str) -> Case:
    if raw.get("batch") not in BATCHES:
        raise ValueError(f"{job}/{raw.get('id')}: batch must be one of {BATCHES}")
    messages = json.loads(raw["messages_json"]) if "messages_json" in raw else []
    if "system" in raw:
        messages = [{"role": "system", "content": raw["system"]}, *messages]
    turns = tuple(raw.get("turns", ()))
    if not turns and not messages:
        raise ValueError(f"{job}/{raw['id']}: needs turns or messages_json")
    if not raw.get("checks"):
        raise ValueError(f"{job}/{raw['id']}: needs at least one check")
    return Case(id=raw["id"], batch=raw["batch"], messages=tuple(messages), turns=turns,
                checks=tuple(raw["checks"]),
                tools=tuple(json.loads(raw["tools_json"])) if "tools_json" in raw else (),
                label=raw.get("label"), max_tokens=raw.get("max_tokens", 8192))


def load(folder: Path, names: Sequence[str] | None = None) -> list[Job]:
    """Read the job files (all, or the named ones). Case ids must be unique in a job."""
    jobs = []
    for path in sorted(folder.glob("*.toml")):
        raw = tomllib.loads(path.read_text(encoding="utf-8"))
        if names and raw["name"] not in names:
            continue
        cases = tuple(_case(c, raw["name"]) for c in raw["cases"])
        ids = [c.id for c in cases]
        if len(set(ids)) != len(ids):
            raise ValueError(f"{raw['name']}: duplicate case ids")
        jobs.append(Job(raw["name"], raw["role"], raw.get("about", ""), cases))
    if names and {j.name for j in jobs} != set(names):
        raise ValueError(f"unknown jobs: {sorted(set(names) - {j.name for j in jobs})}")
    return jobs


def balanced_accuracy(rows: Iterable[Mapping[str, Any]]) -> tuple[float, float, float] | None:
    """(accuracy, balanced accuracy, accuracy of always saying no) for labelled rows.

    Plain accuracy flatters a model that always answers no when most labels are no."""
    right = {True: 0, False: 0}
    total = {True: 0, False: 0}
    for row in rows:
        label = row.get("label")
        if label is None:
            continue
        total[label] += 1
        right[label] += bool(row["passed"])
    count = total[True] + total[False]
    if not total[True] or not total[False]:
        return None
    balanced = (right[True] / total[True] + right[False] / total[False]) / 2
    return (right[True] + right[False]) / count, balanced, total[False] / count


Tally = dict[str, dict[str, dict[str, dict[str, int]]]]


def tally(rows: Iterable[Mapping[str, Any]]) -> Tally:
    """model -> job -> batch -> {passed, total, cut_off} from the `case` rows."""
    out: Tally = defaultdict(lambda: defaultdict(lambda: defaultdict(
        lambda: {"passed": 0, "total": 0, "cut_off": 0})))
    for row in rows:
        if row.get("step") != "case":
            continue
        cell = out[row["model"]][row["job"]][row["batch"]]
        cell["total"] += 1
        cell["passed"] += bool(row["passed"])
        cell["cut_off"] += bool(row.get("cut_off"))
    return out


def effort(rows: Iterable[Mapping[str, Any]]) -> dict[tuple[str, str], tuple[int, float]]:
    """(model, job) -> median tokens written and median seconds per attempt."""
    tokens: dict[tuple[str, str], list[float]] = defaultdict(list)
    seconds: dict[tuple[str, str], list[float]] = defaultdict(list)
    for row in rows:
        if row.get("step") == "case" and row.get("gen_n") is not None:
            tokens[(row["model"], row["job"])].append(row["gen_n"])
            seconds[(row["model"], row["job"])].append(row["wall_s"])
    return {key: (round(statistics.median(tokens[key])), round(statistics.median(seconds[key]), 1))
            for key in tokens}


def rate(cell: Mapping[str, int]) -> float:
    return cell["passed"] / cell["total"] if cell["total"] else 0.0


def verdict(batches: Mapping[str, Mapping[str, int]]) -> str:
    """`good`, `weak` or `unsettled` (the two batches disagree), or `incomplete`."""
    if set(batches) != set(BATCHES):
        return "incomplete"
    rates = [rate(batches[b]) for b in BATCHES]
    if abs(rates[0] - rates[1]) > UNSTABLE_GAP:
        return "unsettled"
    return "good" if min(rates) >= GOOD_RATE else "weak"


def fit_roles(states: Mapping[str, str], roles: Mapping[str, str]) -> list[str]:
    """Roles whose jobs were all run and all came out good (a role with a weak job is
    not listed, even if another of its jobs is good)."""
    by_role: dict[str, list[str]] = defaultdict(list)
    for job, role in roles.items():
        by_role[role].append(job)
    return sorted(role for role, names in by_role.items()
                  if all(states.get(name) == "good" for name in names))


def report(rows: Sequence[Mapping[str, Any]], jobs: Sequence[Job]) -> str:
    """One table per model: each job's pass rate per batch, a verdict, and the roles."""
    roles = {j.name: j.role for j in jobs}
    labelled: dict[tuple[str, str], list[Mapping[str, Any]]] = defaultdict(list)
    for row in rows:
        if row.get("step") == "case" and row.get("label") is not None:
            labelled[(row["model"], row["job"])].append(row)
    cost = effort(rows)
    lines: list[str] = []
    for model, by_job in sorted(tally(rows).items()):
        lines += [f"## {model}", "",
                  "| Job | A | B | Cut off | Tokens (median) | Seconds (median) | Verdict |",
                  "|---|---|---|---|---|---|---|"]
        states: dict[str, str] = {}
        for job in sorted(by_job):
            cells = by_job[job]
            shown = [f"{cells[b]['passed']}/{cells[b]['total']}" if b in cells else "-"
                     for b in BATCHES]
            cut = sum(c["cut_off"] for c in cells.values())
            state = verdict(cells)
            tokens, seconds = cost.get((model, job), ("-", "-"))
            lines.append(f"| {job} | {shown[0]} | {shown[1]} | {cut} | {tokens} | {seconds} "
                         f"| {state} |")
            if job in roles:
                states[job] = state
            scores = balanced_accuracy(labelled.get((model, job), ()))
            if scores:
                lines.append(f"| {job} (yes/no) | accuracy {scores[0]:.0%} | balanced "
                             f"{scores[1]:.0%} | always-no {scores[2]:.0%} | | | |")
        lines += ["", "Looks fit for: " + (", ".join(fit_roles(states, roles)) or "none yet"), ""]
    return "\n".join(lines)


def regrade(results: Results, jobs: Sequence[Job]) -> list[dict[str, Any]]:
    """The run's case rows scored again with the current job files, from the saved
    replies. A row is kept as it was when its case no longer exists, or when a tool case
    has no saved tool calls (runs before they were saved)."""
    cases = {(job.name, case.id): case for job in jobs for case in job.cases}
    rows = []
    for row in results.rows():
        case = cases.get((row.get("job"), row.get("case")))
        if row["step"] != "case" or case is None:
            rows.append(row)
            continue
        folder = results.model_folder(row["model"]) / row["job"]
        stem = f"{case.id}.{row['run']}"
        tools = folder / f"{stem}.tools.json"
        if case.tools and not tools.exists() and "tool_call" in {c["type"] for c in case.checks}:
            rows.append(row)
            continue
        reply = (folder / f"{stem}.reply.md").read_text(encoding="utf-8")
        calls = json.loads(tools.read_text(encoding="utf-8")) if tools.exists() else []
        outcome = job_checks.run(case.checks, job_checks.Reply(reply, calls, "\n".join(case.turns)))
        rows.append({**row, "label": case.label, "passed": not row["cut_off"] and all(ok for ok, _ in outcome),
                     "checks": [{"type": spec["type"], "ok": ok, "detail": detail}
                                for spec, (ok, detail) in zip(case.checks, outcome)]})
    return rows
