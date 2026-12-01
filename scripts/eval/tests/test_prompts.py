"""The four short prompts, the game prompt and the shuffled copies."""
from __future__ import annotations

import json
from typing import Any

from common.results import Results
from graders import blind
from stages import prompts, shooter
from tests.support import TempTest

PAGE = "<!DOCTYPE html><html><body>{}</body></html>"


class FakeServer:
    def __init__(self, reply: str, finish: str = "stop") -> None:
        self.reply, self.finish = reply, finish
        self.sent: list[tuple[str, str, int, int]] = []

    def loaded(self, model: str) -> None:
        pass

    def alive(self) -> bool:
        return True

    def chat(self, model: str, step: str, messages: list[dict[str, Any]], max_tokens: int,
             seed: int = 42) -> tuple[dict[str, Any], dict[str, Any]]:
        self.sent.append((step, messages[0]["content"], max_tokens, seed))
        return ({"finish": self.finish},
                {"content": self.reply, "reasoning_content": "thought"})


class PromptRunTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.results = Results(self.top, "run-1")
        self.results.create()

    def test_cut_off_reply_is_recorded(self) -> None:
        server = FakeServer("half an ans", finish="length")
        prompts.PromptRun(server, self.results, seed=1).check("small")
        rows = self.results.rows()
        self.assertEqual([r["step"] for r in rows], list(prompts.NAMES))
        self.assertTrue(all(r["cut_off"] for r in rows))
        self.assertEqual((self.results.folder / "small" / "debug.reply.md").read_text("utf-8"),
                         "half an ans")

    def test_each_prompt_is_a_fresh_conversation_with_the_seed(self) -> None:
        server = FakeServer("ok")
        prompts.PromptRun(server, self.results, seed=3).check("small")
        self.assertEqual([(s[0], s[2], s[3]) for s in server.sent],
                         [(name, prompts.MAX_TOKENS, 3) for name in prompts.NAMES])
        self.assertEqual(server.sent[0][1], prompts.texts()["debug"])
        self.assertFalse(self.results.rows()[0]["cut_off"])

    def test_html_is_taken_from_the_reply(self) -> None:
        first, last = PAGE.format("one"), PAGE.format("two")
        self.assertEqual(shooter.html_of(f"draft {first}\nfinal:\n```html\n{last}\n```"), last)
        self.assertEqual(shooter.html_of("<html><p>x</p></html>"), "<html><p>x</p></html>")
        self.assertIsNone(shooter.html_of("<!DOCTYPE html><html> cut off"))

    def test_game_page_is_saved_but_not_run(self) -> None:
        server = FakeServer(f"here:\n{PAGE.format('game')}")
        shooter.ShooterRun(server, self.results, seed=2).check("small")
        folder = self.results.folder / "small"
        self.assertEqual((folder / "index.html").read_text("utf-8"), PAGE.format("game"))
        self.assertEqual(sorted(p.name for p in folder.iterdir()),
                         ["index.html", "reasoning.txt", "reply.md"])
        self.assertEqual(self.results.rows()[0]["seed"], 2)


class BlindTest(TempTest):
    MODELS = ("Alpha-7B", "Beta-9B", "Gamma-3B")

    def setUp(self) -> None:
        super().setUp()
        for run, model in zip(("a", "a", "b"), self.MODELS):
            for prompt in blind.PROMPTS:
                self.write(f"{run}/{model}/{prompt}.reply.md", f"{prompt} from {model}")

    def test_shuffled_names_do_not_show_the_model(self) -> None:
        out = self.top / "blind-1"
        blind.copy(out, [self.top / "a", self.top / "b"])
        names = sorted(p.name for p in out.iterdir())
        self.assertEqual(names, sorted(f"{p}-{x}.md" for p in blind.PROMPTS for x in "ABC"))
        key = json.loads((self.top / "blind-1.key.json").read_text("utf-8"))
        for name in names:
            prompt = name.rsplit("-", 1)[0]
            self.assertEqual((out / name).read_text("utf-8"), f"{prompt} from {key[name]}")

    def test_existing_copies_are_not_replaced(self) -> None:
        blind.copy(self.top / "blind-1", [self.top / "a"])
        with self.assertRaises(FileExistsError):
            blind.copy(self.top / "blind-1", [self.top / "b"])

    def test_source_without_replies_is_refused(self) -> None:
        (self.top / "empty").mkdir()
        with self.assertRaisesRegex(ValueError, "empty"):
            blind.copy(self.top / "blind-1", [self.top / "a", self.top / "empty"])
        self.assertFalse((self.top / "blind-1").exists())
