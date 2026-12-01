"""`manifest.json` in each results folder: what produced these numbers.

Compare two runs only when these match. No server section, secrets or folder names
are written.
"""
from __future__ import annotations

import hashlib
import json
import re
import subprocess
import time
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path, PureWindowsPath
from typing import Any

SECRET = re.compile(r"(?i)api[-_]?key|token$|secret|password")
HIDDEN = "<hidden>"
SECTIONS = ("backend", "model", "kv_cache")
FILE_SUFFIXES = {".gguf", ".exe", ".dll", ".json", ".jinja", ".txt", ".toml", ".log", ".bin",
                 ".gbnf", ".yaml", ".yml"}


def text_hash(text: str) -> str:
    return hashlib.sha256(text.replace("\r\n", "\n").encode("utf-8")).hexdigest()


def _name_only(value: str) -> str:
    """The last part of a path; patterns and other text are returned as they are."""
    if value.startswith("-") and "=" in value:
        flag, _, rest = value.partition("=")
        return f"{flag}={_name_only(rest)}"
    path = PureWindowsPath(value)
    is_path = (path.drive or value.startswith(("/", "~/", "~\\"))
               or path.suffix.lower() in FILE_SUFFIXES)
    return path.name if is_path else value


def _flags(values: Sequence[Any]) -> list[Any]:
    cleaned, hide_next = [], False
    for value in values:
        if not isinstance(value, str):
            cleaned.append(value)
        elif hide_next:
            cleaned.append(HIDDEN)
            hide_next = False
        elif value.startswith("-") and SECRET.search(value.split("=")[0].removesuffix("-file")):
            cleaned.append(value.split("=")[0] + (f"={HIDDEN}" if "=" in value else ""))
            hide_next = "=" not in value
        else:
            cleaned.append(_name_only(value))
    return cleaned


def clean(value: Any, key: str = "") -> Any:
    """A config value with secrets left out and paths cut to their last part."""
    if isinstance(value, Mapping):
        return {k: clean(v, k) for k, v in value.items() if not SECRET.search(k)}
    if isinstance(value, list):
        return _flags(value) if "flags" in key else [clean(v, key) for v in value]
    return _name_only(value) if isinstance(value, str) else value


def llama_version(binary: str) -> str:
    try:
        run = subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return "unknown"
    lines = (run.stdout + run.stderr).splitlines()
    return next((line.strip() for line in lines if line.startswith("version")), "unknown")


def build(stage: str, config: Mapping[str, Any], config_name: str, models: Sequence[str],
          seed: int | None, prompts: Mapping[str, str], extra: Mapping[str, Any],
          version: Callable[[str], str] = llama_version) -> dict[str, Any]:
    entries = {m["name"]: m for m in config.get("models", [])}
    described = {}
    for name in models:
        entry = entries[name]
        file = Path(entry["path"])
        binary = entry.get("binary_path") or config.get("backend", {}).get("binary_path", "")
        described[name] = {
            "file": file.name,
            "size_bytes": file.stat().st_size if file.is_file() else None,
            "llama_server": version(binary),
            "entry": clean(entry),
        }
    return {"created": time.strftime("%Y-%m-%d %H:%M:%S"), "stage": stage,
            "config": config_name, "seed": seed,
            "settings": {k: clean(config[k], k) for k in SECTIONS if k in config},
            "models": described,
            "prompts": {name: text_hash(text) for name, text in prompts.items()}, **extra}


def write(folder: Path, content: Mapping[str, Any]) -> None:
    (folder / "manifest.json").write_text(json.dumps(content, indent=2), encoding="utf-8")
