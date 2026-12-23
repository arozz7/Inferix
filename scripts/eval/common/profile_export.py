"""Build `model-profiles.json` from test results, the config's model files and notes.

For each model named in the notes file this reads one sweep folder (speed, recall,
tool checks) and one jobs folder (verdicts, effort), describes the model files that are
on disk now (size and sha256), and refuses to continue when the results were measured on
a different file than the one on disk, unless told to. The result is checked by
`common.profiles.validate` before it is returned.
"""
from __future__ import annotations

import copy
import json
import time
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import Any

from common import jobs as job_files
from common import manifest, profiles
from common.results import Results

Digest = Callable[[Path], str | None]


class StaleResults(profiles.ProfileError):
    """The results belong to an older copy of a model file."""


def _rows(root: Path, folder: str | None, model: str,
          job_defs: Sequence[job_files.Job] | None = None) -> list[dict[str, Any]]:
    """The model's rows from a results folder. Job rows are scored again with the current
    job files (`job_defs`), so a corrected check never leaves an old verdict behind."""
    if not folder:
        return []
    results = Results(root, folder)
    rows = job_files.regrade(results, job_defs) if job_defs is not None else results.rows()
    return [r for r in rows if r.get("model") == model]


def _folders(value: str | Sequence[str] | None) -> list[str]:
    """A notes entry may name one results folder or a list of them."""
    if not value:
        return []
    return [value] if isinstance(value, str) else list(value)


def _manifest(root: Path, folder: str | None) -> dict[str, Any]:
    file = Results(root, folder).folder / "manifest.json" if folder else None
    return json.loads(file.read_text(encoding="utf-8-sig")) if file and file.is_file() else {}


def speed(rows: Sequence[Mapping[str, Any]]) -> dict[str, Any]:
    """Reply and reading speed, recall and tool checks from a sweep's rows."""
    by_step = {r["step"]: r for r in rows}
    out: dict[str, Any] = {}
    if "short-summary" in by_step:
        out["reply_tps_short"] = by_step["short-summary"]["decode_median"]
    out["depths"] = [{"tokens": by_step[s]["depth"], "read_tps": by_step[s]["prefill_tps"],
                      "reply_tps": by_step[s]["decode_tps"], "recall": f"{by_step[s]['found']}/3"}
                     for s in ("half", "full") if s in by_step and "depth" in by_step[s]]
    if "load" in by_step:
        out["load_s"] = by_step["load"]["wall_s"]
    if "memory-after-load" in by_step:
        out["memory_gib"] = by_step["memory-after-load"].get("gpu_gib", [])
    out["tools_ok"] = by_step.get("tool-script", {}).get("exit") == 0
    out["pi_ok"] = bool(by_step.get("pi-tasks", {}).get("correct")) and all(
        by_step["pi-tasks"]["correct"])
    return out


def job_results(rows: Sequence[Mapping[str, Any]], model: str) -> dict[str, Any]:
    """Per job: batch counts, verdict, median effort (and balanced accuracy for yes/no)."""
    cells = job_files.tally(rows).get(model, {})
    cost = job_files.effort(rows)
    out: dict[str, Any] = {}
    for job, batches in cells.items():
        entry: dict[str, Any] = {b: f"{batches[b]['passed']}/{batches[b]['total']}"
                                 for b in job_files.BATCHES if b in batches}
        entry.setdefault("A", "0/0")
        entry.setdefault("B", "0/0")
        entry["verdict"] = job_files.verdict(batches)
        entry["cut_off"] = sum(c["cut_off"] for c in batches.values())
        if (model, job) in cost:
            entry["median_tokens"], entry["median_s"] = cost[(model, job)]
        scores = job_files.balanced_accuracy(
            r for r in rows if r.get("job") == job and r.get("step") == "case")
        if scores:
            entry["balanced_accuracy"] = round(scores[1], 3)
        out[job] = entry
    return out


def roles(results: Mapping[str, Any], job_roles: Mapping[str, str],
          blind_graded: Sequence[str] = ()) -> dict[str, list[str]]:
    """Roles split into fit (all their jobs good), not fit and untested (a job missing)."""
    by_role: dict[str, list[str]] = {}
    for job, role in job_roles.items():
        by_role.setdefault(role, []).append(job)
    out: dict[str, list[str]] = {"fit": [], "not_fit": [], "untested": []}
    for role, names in sorted(by_role.items()):
        verdicts = [results.get(n, {}).get("verdict") for n in names]
        if any(v in (None, "incomplete") for v in verdicts):
            out["untested"].append(role)
        elif all(v == "good" for v in verdicts):
            out["fit"].append(role)
        else:
            out["not_fit"].append(role)
    out["rules_only"] = [r for r in out["fit"]
                         if r in profiles.RULES_ONLY_ROLES and r not in blind_graded]
    return out


def withhold(role_lists: dict[str, list[str]], withheld: Mapping[str, str]) -> list[str]:
    """Move roles the notes withhold out of `fit` (and `rules_only`) into `not_fit`, and
    return a caveat for each. The tests cannot see everything a role needs: a model can pass
    every job of a role and still be known to be poor at it from other results."""
    caveats = []
    for role, reason in withheld.items():
        for key in ("fit", "rules_only", "untested"):
            if role in role_lists[key]:
                role_lists[key].remove(role)
        if role not in role_lists["not_fit"]:
            role_lists["not_fit"].append(role)
        caveats.append(f"Not recommended as {role}: {reason}")
    return caveats


def describe_files(entry: Mapping[str, Any], digest: Digest) -> list[dict[str, Any]]:
    files = []
    for path in manifest.model_files(entry):
        if path.is_file():
            files.append({"name": path.name, "size_bytes": path.stat().st_size,
                          "sha256": digest(path)})
    return files


def check_same_file(name: str, files: Sequence[Mapping[str, Any]], measured: Mapping[str, str],
                    allow_stale: bool) -> list[str]:
    """Names whose checksum differs from the one the results were measured on."""
    differs = [f["name"] for f in files
               if f["name"] in measured and measured[f["name"]] != f["sha256"]]
    if differs and not allow_stale:
        raise StaleResults(f"{name}: results were measured on a different copy of "
                           f"{', '.join(differs)} (use --allow-stale to export anyway)")
    return differs


def inherited(name: str, note: Mapping[str, Any], source: Mapping[str, Any],
              entry: Mapping[str, Any], digest: Digest) -> dict[str, Any]:
    """A model that is the same weights run another way (a quant, a drafter): it takes the
    results of `source`, its own files and settings, and says that the results are borrowed.
    Only the speed figures given in the notes are kept; the source's were measured on it."""
    settings = {k: entry[k] for k in ("context_size", "devices", "tensor_split",
                                      "ubatch_size") if k in entry}
    if "load" in entry:
        load = dict(entry["load"])
        if load.get("draft_model"):      # a file name, never the folder it is in
            load["draft_model"] = Path(str(load["draft_model"])).name
        settings["load"] = load
    return {**copy.deepcopy(dict(source)), "name": name, "files": describe_files(entry, digest),
            "measured": {**source["measured"], "backend": note.get("backend", "")},
            "speed": {"depths": [], **note.get("speed", {})}, "settings": settings,
            "caveats": [*note.get("caveats", []),
                        f"results inherited from {source['name']}; not measured on this file or setup"]}


def quality_order(quality: Mapping[str, Any], tasks: Mapping[str, str],
                  names: Sequence[str]) -> dict[str, list[dict[str, Any]]]:
    """The owner's curated order per role, checked against the models and the roles."""
    order: dict[str, list[dict[str, Any]]] = {}
    for key, entries in quality.get("order", {}).items():
        if key != "default" and key not in tasks.values():
            raise profiles.ProfileError(f"quality order for unknown role {key!r}")
        seen: list[str] = []
        for entry in entries:
            model, basis = entry.get("model"), str(entry.get("basis", "")).strip()
            if model not in names:
                raise profiles.ProfileError(f"quality order {key}: {model!r} is not an exported model")
            if not basis:
                raise profiles.ProfileError(f"quality order {key}: {model} has no basis")
            if model in seen:
                raise profiles.ProfileError(f"quality order {key}: {model} is listed twice")
            seen.append(model)
            order.setdefault(key, []).append(
                {"model": model, "basis": basis, "caveats": list(entry.get("caveats", []))})
    return order


def build(root: Path, notes: Mapping[str, Any], entries: Mapping[str, Mapping[str, Any]],
          job_defs: Sequence[job_files.Job], digest: Digest, allow_stale: bool = False,
          today: str | None = None, quality: Mapping[str, Any] | None = None) -> dict[str, Any]:
    job_roles = {j.name: j.role for j in job_defs}
    models: list[dict[str, Any]] = []
    borrowed = {n: note for n, note in notes.get("models", {}).items() if "profile_from" in note}
    for name, note in notes.get("models", {}).items():
        if name in borrowed:
            continue
        row_name = note.get("row_model", name)
        sweep_rows = _rows(root, note.get("sweep"), row_name)
        job_folders = _folders(note.get("jobs"))
        job_rows = [r for folder in job_folders for r in _rows(root, folder, row_name, job_defs)]
        if name not in entries:
            raise profiles.ProfileError(f"{name} is not a model in the config")
        sweep_made = _manifest(root, note.get("sweep"))
        made = sweep_made.get("models", {}).get(row_name, {})
        recorded = made.get("sha256") or {}
        created = sweep_made.get("created") or _manifest(root, (job_folders or [None])[0]).get("created")
        measured = {k: v for k, v in {**note.get("sha256", {}), **recorded}.items() if v}
        files = describe_files(entries[name], digest)
        differs = check_same_file(name, files, measured, allow_stale)
        results = job_results(job_rows, row_name)
        extra = [f"results are from an older copy of {', '.join(differs)}"] if differs else []
        role_lists = roles(results, job_roles, note.get("blind_graded", ()))
        extra += withhold(role_lists, note.get("withhold_roles", {}))
        entry = made.get("entry", {})
        models.append({
            "name": name, "status": "current" if (sweep_rows or job_rows) else "untested",
            "files": files,
            "measured": {"date": (created or note.get("measured") or "")[:10],
                         "llama_cpp": made.get("llama_server", "unknown"),
                         "backend": note.get("backend", "")},
            "speed": speed(sweep_rows), "jobs": results,
            "roles": role_lists,
            "settings": {k: entry[k] for k in ("context_size", "devices", "tensor_split",
                                               "ubatch_size", "load") if k in entry},
            "caveats": [*note.get("caveats", []), *extra]})
    for name, note in borrowed.items():
        source = next((m for m in models if m["name"] == note["profile_from"]), None)
        if source is None:
            raise profiles.ProfileError(f"{name}: profile_from {note['profile_from']!r} is not an exported model")
        if name not in entries:
            raise profiles.ProfileError(f"{name} is not a model in the config")
        models.append(inherited(name, note, source, entries[name], digest))
    tasks = notes.get("tasks") or dict(profiles.DEFAULT_TASKS)
    result = {"schema": profiles.SCHEMA, "generated": today or time.strftime("%Y-%m-%d"),
              "tasks": tasks, "job_roles": job_roles, "models": models}
    if quality and quality.get("order"):
        result["quality_order"] = quality_order(quality, tasks, [m["name"] for m in models])
    profiles.validate(result)
    return result
