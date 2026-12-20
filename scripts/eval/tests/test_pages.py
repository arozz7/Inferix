"""The page stage saves each reply and its page, and the blind copies hide the models."""
from __future__ import annotations

import json
from typing import Any

from common.results import Results
from graders import blind
from stages import pages
from tests.support import TempTest

DOC = "<!DOCTYPE html><html><body>{}</body></html>"


class FakeServer:
    def __init__(self, reply: str, finish: str = "stop") -> None:
        self.reply, self.finish = reply, finish
        self.sent: list[tuple[str, int, int]] = []

    def loaded(self, model: str) -> None:
        pass

    def alive(self) -> bool:
        return True

    def chat(self, model: str, step: str, messages: list[dict[str, Any]], max_tokens: int,
             seed: int = 42) -> tuple[dict[str, Any], dict[str, Any]]:
        self.sent.append((step, max_tokens, seed))
        return {"finish": self.finish}, {"content": self.reply, "reasoning_content": "r"}


class PagesRunTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.results = Results(self.top, "run-1")
        self.results.create()

    def test_prompts_are_original_files_with_no_outside_downloads(self) -> None:
        self.assertEqual(pages.names(), ["landing", "lantern", "orrery"])
        for text in pages.texts().values():
            self.assertNotIn("http://", text)
        self.assertEqual(sorted(pages.texts(["orrery"])), ["page-orrery"])
        with self.assertRaises(ValueError):
            pages.texts(["nope"])

    def test_page_is_taken_from_the_reply_and_saved_per_page(self) -> None:
        server = FakeServer("Here:\n```html\n" + DOC.format("hi") + "\n```")
        pages.PagesRun(server, self.results, ["orrery", "landing"], seed=2).check("m")  # type: ignore[arg-type]
        saved = self.results.folder / "m" / "orrery" / "index.html"
        self.assertEqual(saved.read_text("utf-8"), DOC.format("hi"))
        self.assertEqual([(s[1], s[2]) for s in server.sent], [(pages.MAX_TOKENS, 2)] * 2)
        rows = self.results.rows()
        self.assertTrue(all(r["html_chars"] > 0 and not r["cut_off"] for r in rows if "page" in r["step"]))

    def test_reply_without_a_page_and_a_cut_off_are_recorded(self) -> None:
        server = FakeServer("sorry, no page", finish="length")
        pages.PagesRun(server, self.results, ["orrery"]).check("m")  # type: ignore[arg-type]
        (row,) = self.results.rows()
        self.assertEqual((row["html_chars"], row["cut_off"]), (0, True))
        self.assertFalse((self.results.folder / "m" / "orrery" / "index.html").exists())


class BlindPagesTest(TempTest):
    def test_copies_are_shuffled_and_keyed(self) -> None:
        for model in ("big", "small"):
            self.write(f"run/{model}/orrery/index.html", f"page of {model}")
            self.write(f"run/{model}/orrery/desktop-2.png", "png")
        out = self.top / "blind"
        key = blind.copy_pages(out, [self.top / "run"], ["orrery"])
        self.assertEqual(sorted(key.values()), ["big", "small"])
        for folder, model in key.items():
            self.assertEqual((out / folder / "index.html").read_text("utf-8"), f"page of {model}")
            self.assertTrue((out / folder / "desktop-2.png").exists())
        self.assertEqual(json.loads((self.top / "blind.key.json").read_text("utf-8")), key)

    def test_no_pages_is_an_error(self) -> None:
        with self.assertRaises(ValueError):
            blind.copy_pages(self.top / "blind", [self.top], ["orrery"])
