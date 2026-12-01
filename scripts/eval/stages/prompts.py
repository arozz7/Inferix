"""One attempt per model at each of the four short prompts, in fresh conversations.

Replies and reasoning are saved under `<results>/<model>/`. The grading rules are in
`prompts/rubric.md`; nothing here runs a reply.
"""
from __future__ import annotations

from collections.abc import Sequence
from pathlib import Path
from typing import Any

from common.inferix import Inferix
from common.results import Results

FOLDER = Path(__file__).resolve().parent.parent / "prompts"
NAMES = ("debug", "ambiguity", "edge_cases", "refactor")
MAX_TOKENS = 32768
SEED = 1


def texts(names: Sequence[str] = NAMES) -> dict[str, str]:
    return {name: (FOLDER / f"{name}.txt").read_text(encoding="utf-8") for name in names}


def save_reply(folder: Path, message: dict[str, Any], prefix: str = "") -> str:
    """Write the reply and the reasoning, and return the reply."""
    reply = message.get("content") or ""
    (folder / f"{prefix}reply.md").write_text(reply, encoding="utf-8")
    (folder / f"{prefix}reasoning.txt").write_text(
        message.get("reasoning_content") or "", encoding="utf-8")
    return reply


class PromptRun:
    def __init__(self, server: Inferix, results: Results, seed: int = SEED) -> None:
        self.server = server
        self.results = results
        self.seed = seed

    def check(self, model: str) -> None:
        self.server.loaded(model)
        folder = self.results.model_folder(model)
        folder.mkdir()
        for name, prompt in texts().items():
            try:
                row, message = self.server.chat(
                    model, name, [{"role": "user", "content": prompt}], MAX_TOKENS,
                    seed=self.seed)
            except Exception as error:
                self.results.record(model, name, error=repr(error)[:500])
                if not self.server.alive():
                    raise
                continue
            reply = save_reply(folder, message, f"{name}.")
            self.results.record(model, name, **row, seed=self.seed, reply_chars=len(reply),
                                cut_off=row.get("finish") == "length")
