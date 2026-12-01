"""One results folder per run, with its rows in `results.jsonl`."""
from __future__ import annotations

import json
import os
import re
import time
from pathlib import Path
from typing import Any

PLAIN_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")


class Results:
    def __init__(self, root: Path, name: str) -> None:
        if not PLAIN_NAME.fullmatch(name):
            raise ValueError(f"results name must be a plain folder name: {name!r}")
        self.folder = root / name
        self.file = self.folder / "results.jsonl"

    def create(self) -> None:
        """Make the folder. A folder that already has rows is not written over."""
        if self.file.exists():
            raise ValueError(f"{self.folder} has results: choose a new results name")
        self.folder.mkdir(parents=True, exist_ok=True)

    def model_folder(self, model: str) -> Path:
        return self.folder / re.sub(r"[^A-Za-z0-9._-]", "_", model)

    def record(self, model: str, step: str, **fields: Any) -> dict[str, Any]:
        row = {"time": time.strftime("%H:%M:%S"), "model": model, "step": step, **fields}
        with open(self.file, "a", encoding="utf-8") as out:
            out.write(json.dumps(row) + "\n")
            out.flush()
            os.fsync(out.fileno())
        print(json.dumps(row)[:600], flush=True)
        return row

    def rows(self) -> list[dict[str, Any]]:
        return [json.loads(line) for line in self.file.read_text(encoding="utf-8").splitlines()]
