"""One attempt per model at each single-file page prompt (a 3D scene, a game, a site).

Each reply is saved, with the last HTML document in it as `<model>/<page>/index.html`.
The pages are not opened here: read them, then run `pages check`. Use another seed
for a further attempt.
"""
from __future__ import annotations

from collections.abc import Sequence
from pathlib import Path

from common.inferix import Inferix
from common.results import Results
from stages import prompts, shooter

FOLDER = Path(__file__).resolve().parent.parent / "prompts" / "pages"
MAX_TOKENS = 65536   # a page can take 40,000 tokens of reasoning before the first tag


def names() -> list[str]:
    return sorted(path.stem for path in FOLDER.glob("*.txt"))


def texts(chosen: Sequence[str] | None = None) -> dict[str, str]:
    wanted = list(chosen) if chosen else names()
    unknown = [name for name in wanted if name not in names()]
    if unknown:
        raise ValueError(f"unknown pages: {unknown}")
    return {f"page-{name}": (FOLDER / f"{name}.txt").read_text(encoding="utf-8")
            for name in wanted}


class PagesRun:
    def __init__(self, server: Inferix, results: Results, chosen: Sequence[str] | None = None,
                 seed: int = prompts.SEED) -> None:
        self.server, self.results, self.seed = server, results, seed
        self.pages = texts(chosen)

    def check(self, model: str) -> None:
        self.server.loaded(model)
        folder = self.results.model_folder(model)
        folder.mkdir()
        for key, prompt in self.pages.items():
            name = key.removeprefix("page-")
            try:
                row, message = self.server.chat(
                    model, key, [{"role": "user", "content": prompt}], MAX_TOKENS,
                    seed=self.seed)
            except Exception as error:
                self.results.record(model, key, error=repr(error)[:500])
                if not self.server.alive():
                    raise
                continue
            page_folder = folder / name
            page_folder.mkdir()
            html = shooter.html_of(prompts.save_reply(page_folder, message))
            if html:
                (page_folder / "index.html").write_text(html, encoding="utf-8")
            self.results.record(model, key, **row, seed=self.seed,
                                cut_off=row.get("finish") == "length",
                                html_chars=len(html) if html else 0)
