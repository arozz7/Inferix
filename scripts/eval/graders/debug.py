"""Run a model's fix for the debug prompt on coloured and plain log files.

This runs the file in this process: read it first. It covers the two run checks in
`prompts/rubric.md`; the cause and the explanation are graded by reading.
"""
from __future__ import annotations

import importlib.util
import json
import tempfile
from pathlib import Path
from typing import Any

STAMP = "2026-11-30T18:30:1{n}.524497Z"
FIRST = ["--model", "model.gguf", "--port", "7433"]
LONGER = ["--model", "models/a/b-Q6_K_M.gguf", "--host", "127.0.0.1",
          "--port", "7433", "--device", "Vulkan0,Vulkan1", "--ctx-size", "262144"]


def log_line(n: int, arguments: list[str], coloured: bool) -> str:
    """One start record as tracing-subscriber writes it."""
    def style(code: int, text: str) -> str:
        return f"\x1b[{code}m{text}\x1b[0m" if coloured else text

    fields = " ".join(style(3, key) + style(2, "=") + value for key, value in
                      (("binary", "llama-server.exe"), ("args", json.dumps(arguments))))
    return (f"{style(2, STAMP.format(n=n))} {style(32, ' INFO')} "
            f"spawning llama-server subprocess {fields}")


def grade(path: Path, function: str = "base_args") -> dict[str, Any]:
    spec = importlib.util.spec_from_file_location("candidate", path)
    if spec is None or spec.loader is None:
        raise ValueError(f"not a Python file: {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    reader = getattr(module, function)
    results: dict[str, str] = {}
    with tempfile.TemporaryDirectory() as folder:
        for coloured in (True, False):
            for label, first, second in (("prompt", FIRST, LONGER), ("longer", LONGER, FIRST)):
                log = Path(folder) / f"{label}-{coloured}.log"
                lines = ["INFO starting", log_line(3, first, coloured), "INFO ready",
                         log_line(4, second, coloured), ""]
                log.write_text("\n".join(lines), encoding="utf-8")
                key = f"{'coloured' if coloured else 'plain'} {label}"
                try:
                    got = reader(str(log))
                    results[key] = "ok" if got == first else f"wrong: {got!r}"[:300]
                except Exception as error:
                    results[key] = repr(error)[:300]

    def all_ok(kind: str) -> bool:
        return all(v == "ok" for k, v in results.items() if k.startswith(kind))

    return {"results": results, "coloured_points": 2 if all_ok("coloured") else 0,
            "plain_points": 1 if all_ok("plain") else 0}
