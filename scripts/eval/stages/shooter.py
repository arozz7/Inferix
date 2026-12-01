"""One attempt per model at the single-file game prompt.

Saves the reply and the last HTML document in it. The page is not opened here: read
it, then run `shooter check` on it. Use another seed for a further attempt.
"""
from __future__ import annotations

import re

from common.inferix import Inferix
from common.results import Results
from stages import prompts

NAME = "shooter"


def html_of(reply: str) -> str | None:
    """The last complete HTML document in the reply, or None."""
    for pattern in (r"(?is)(<!doctype html.*?</html>)", r"(?is)(<html.*?</html>)"):
        documents = re.findall(pattern, reply)
        if documents:
            return documents[-1]
    return None


class ShooterRun:
    def __init__(self, server: Inferix, results: Results, seed: int = prompts.SEED) -> None:
        self.server = server
        self.results = results
        self.seed = seed

    def check(self, model: str) -> None:
        self.server.loaded(model)
        prompt = prompts.texts((NAME,))[NAME]
        row, message = self.server.chat(
            model, NAME, [{"role": "user", "content": prompt}], prompts.MAX_TOKENS,
            seed=self.seed)
        folder = self.results.model_folder(model)
        folder.mkdir()
        page = html_of(prompts.save_reply(folder, message))
        if page:
            (folder / "index.html").write_text(page, encoding="utf-8")
        self.results.record(model, NAME, **row, seed=self.seed,
                            cut_off=row.get("finish") == "length",
                            html_chars=len(page) if page else 0)
