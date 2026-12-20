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


def model_files(entry: Mapping[str, Any]) -> list[Path]:
    """The model file, its other parts when split (`-00001-of-00002`), and its projector."""
    main = Path(entry["path"])
    split = re.match(r"(.*)-\d{5}-of-(\d{5})\.gguf$", main.name)
    parts = (sorted(main.parent.glob(f"{split.group(1)}-?????-of-{split.group(2)}.gguf"))
             if split else [main])
    projector = entry.get("mmproj_path")
    return parts + ([main.parent / projector] if projector else [])


def file_digest(path: Path, cache: Path | None) -> str | None:
    """sha256 of a file. Large models are hashed once: the result is kept in `cache`
    (a local JSON file) and reused while the size and modified time stay the same."""
    if not path.is_file():
        return None
    stat = path.stat()
    try:
        known = json.loads(cache.read_text(encoding="utf-8")) if cache and cache.is_file() else {}
    except (OSError, ValueError):
        known = {}
    seen = known.get(str(path))
    if seen and seen["size"] == stat.st_size and seen["mtime_ns"] == stat.st_mtime_ns:
        return seen["sha256"]
    hasher = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 24), b""):
            hasher.update(block)
    known[str(path)] = {"size": stat.st_size, "mtime_ns": stat.st_mtime_ns,
                        "sha256": hasher.hexdigest()}
    if cache:
        cache.write_text(json.dumps(known, indent=1), encoding="utf-8")
    return hasher.hexdigest()


def llama_version(binary: str) -> str:
    try:
        run = subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return "unknown"
    lines = (run.stdout + run.stderr).splitlines()
    return next((line.strip() for line in lines if line.startswith("version")), "unknown")


def media_files(entry: Mapping[str, Any]) -> list[Path]:
    """Files named in a media model's arguments (weights, VAE, text encoder)."""
    found = (Path(arg) for arg in entry.get("args", []) if isinstance(arg, str)
             and arg.lower().endswith((".gguf", ".safetensors", ".ckpt", ".bin")))
    return [path for path in found if path.is_file()]


def describe_media(entry: Mapping[str, Any],
                   digest: Callable[[Path], str | None]) -> dict[str, Any]:
    """An image or video model: its files by name with checksums, and its settings."""
    return {"sha256": {path.name: digest(path) for path in media_files(entry)},
            "entry": clean({k: v for k, v in entry.items() if k != "name"})}


def build(stage: str, config: Mapping[str, Any], config_name: str, models: Sequence[str],
          seed: int | None, prompts: Mapping[str, str], extra: Mapping[str, Any],
          version: Callable[[str], str] = llama_version,
          digest: Callable[[Path], str | None] = lambda path: None) -> dict[str, Any]:
    entries = {m["name"]: m for m in config.get("models", [])}
    media = {m["name"]: m for m in config.get("media", {}).get("models", [])}
    described = {}
    for name in models:
        if name in media:
            described[name] = describe_media(media[name], digest)
            continue
        entry = entries[name]
        file = Path(entry["path"])
        binary = entry.get("binary_path") or config.get("backend", {}).get("binary_path", "")
        described[name] = {
            "file": file.name,
            "size_bytes": file.stat().st_size if file.is_file() else None,
            "sha256": {f.name: digest(f) for f in model_files(entry)},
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
