"""The model profile file: what Inferix serves to apps that choose a model.

`model-profiles.json` is written by `jobs export` from test results and never edited by
hand. This module holds its schema, the default task words and the checks that run
before a file is written: the shape is valid, and nothing private is in it.
"""
from __future__ import annotations

import json
import re
from collections.abc import Mapping
from typing import Any

SCHEMA = 1
VERDICTS = ("good", "weak", "unsettled", "incomplete")
STATUSES = ("current", "untested")      # `stale` is decided by the server, from file sizes
RULES_ONLY_ROLES = ("story writer",)    # kept to rules by automatic checks; quality unread
DEFAULT_TASKS = {
    "agent-coding": "coding agent",
    "code-review": "code reviewer",
    "planning": "daily driver",
    "reasoning": "daily driver",
    "extraction": "research analyst",
    "summarize": "research analyst",
    "factual-qa": "research analyst",
    "classify": "fast sub-agent",
    "format-strict": "fast sub-agent",
    "story": "story writer",
    "safe-with-untrusted-text": "agent safety",
}
PRIVATE = re.compile(r"(?i)[a-z]:[\\/]|\\\\|/users/|/home/|api[_-]?key|\bsk-[a-z0-9]{8}|hf_[A-Za-z0-9]{12}")


class ProfileError(ValueError):
    """The profile file is not valid or would leak something private."""


def _need(condition: bool, message: str) -> None:
    if not condition:
        raise ProfileError(message)


def validate_model(model: Mapping[str, Any]) -> None:
    name = model.get("name", "?")
    for key in ("name", "status", "files", "jobs", "roles", "speed", "settings", "caveats"):
        _need(key in model, f"{name}: missing {key}")
    _need(model["status"] in STATUSES, f"{name}: bad status {model['status']!r}")
    for file in model["files"]:
        _need(isinstance(file.get("size_bytes"), int) and file["size_bytes"] > 0,
              f"{name}: file {file.get('name')!r} has no size")
        _need(bool(file.get("sha256")), f"{name}: file {file.get('name')!r} has no sha256")
    for job, result in model["jobs"].items():
        _need(result.get("verdict") in VERDICTS, f"{name}/{job}: bad verdict")
        _need(all(b in result for b in ("A", "B")), f"{name}/{job}: needs batches A and B")
    roles = model["roles"]
    _need(set(roles) == {"fit", "not_fit", "untested", "rules_only"}, f"{name}: bad roles keys")
    _need(set(roles["rules_only"]) <= set(roles["fit"]), f"{name}: rules_only must be fit")
    _need(not set(roles["fit"]) & set(roles["not_fit"]), f"{name}: a role is in two lists")


def validate(profiles: Mapping[str, Any]) -> None:
    """Raise `ProfileError` unless the file has the right shape and holds nothing private."""
    _need(profiles.get("schema") == SCHEMA, f"schema must be {SCHEMA}")
    _need(bool(profiles.get("generated")), "missing generated date")
    _need(isinstance(profiles.get("tasks"), dict) and profiles["tasks"], "missing task words")
    job_roles = profiles.get("job_roles")
    _need(isinstance(job_roles, dict) and job_roles, "missing job_roles")
    for model in profiles.get("models", []):
        _need(set(model.get("jobs", {})) <= set(job_roles), f"{model.get('name')}: job not in job_roles")
    names = [m.get("name") for m in profiles.get("models", [])]
    _need(len(names) == len(set(names)), "duplicate model names")
    for model in profiles.get("models", []):
        validate_model(model)
    order = profiles.get("quality_order", {})
    _need(isinstance(order, dict), "quality_order must be a table")
    for key, entries in order.items():
        _need(key == "default" or key in profiles["tasks"].values(),
              f"quality_order: unknown role {key!r}")
        listed = [e.get("model") for e in entries]
        _need(set(listed) <= set(names), f"quality_order {key}: a model is not in the file")
        _need(len(listed) == len(set(listed)), f"quality_order {key}: a model is listed twice")
        _need(all(str(e.get("basis", "")).strip() for e in entries), f"quality_order {key}: missing basis")
    found = PRIVATE.search(json.dumps(profiles))
    _need(found is None, f"private-looking text in the profiles: {found and found.group(0)!r}")
