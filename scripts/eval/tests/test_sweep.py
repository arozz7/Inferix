"""The sweep's steps run against a fake server, without a GPU or a model."""
from __future__ import annotations

import unittest

import subprocess
from pathlib import Path
from typing import Any

from common.results import Results
from stages import pi_tasks, sweep
from tests.support import TempTest


class FakeServer:
    """Answers with the codewords it was sent, as a model with perfect recall would."""

    def __init__(self, repo: Path) -> None:
        self.repo, self.api, self.backend = repo, "http://api", "http://backend"
        self.models = {"small": {"name": "small", "path": "small.gguf", "context_size": 10000}}
        self.asked: list[tuple[str, int]] = []

    def send(self, url: str, body: Any = None) -> Any:
        if url.endswith("/tokenize"):
            return {"tokens": [ord(c) for c in body["content"]]}
        return {"content": "".join(map(chr, body["tokens"]))}

    def chat(self, model: str, step: str, messages: list[dict[str, Any]], max_tokens: int,
             seed: int = 42) -> tuple[dict[str, Any], dict[str, Any]]:
        self.asked.append((step, max_tokens))
        text = messages[0]["content"]
        words = [line.split(" is ")[1].rstrip(".") for line in text.splitlines()
                 if line.startswith("NOTE: the maintenance codeword")]
        return ({"decode_tps": 10.0, "finish": "stop"},
                {"role": "assistant", "content": "\n".join(words)})

    def gpu_memory(self, model: str, step: str) -> None:
        pass

    def loaded(self, model: str) -> None:
        pass

    def alive(self) -> bool:
        return True


class SweepTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.write("registry/index/alpha-1.0.0/src/lib.rs", "fn f() {}\n" * 2000)
        self.results = Results(self.top, "run-1")
        self.results.create()
        self.server = FakeServer(self.top)
        self.sweep = sweep.Sweep(self.server, self.results, self.top / "registry",
                                 ["alpha-1.0.0"])

    def test_long_run_finds_codewords_and_asks_again(self) -> None:
        self.sweep.long_run("small", "full", 2000, follow_up=True)
        full, follow = self.results.rows()
        self.assertEqual((full["found"], full["inconclusive"], full["depth"]), (3, False, 2000))
        self.assertEqual(follow["step"], "follow-up")

    def test_manifest_text_names_the_crates_used(self) -> None:
        self.assertEqual(self.sweep.prompts()["corpus-list"], "alpha-1.0.0")

    def test_short_replies_are_summarised(self) -> None:
        self.sweep.short_replies("small")
        self.assertEqual(self.results.rows()[-1]["decode_median"], 10.0)
        self.assertEqual(len(self.results.rows()), len(sweep.SHORT_PROMPTS) + 1)

    def test_a_failing_step_is_recorded_and_the_rest_run(self) -> None:
        done: list[str] = []

        def broken() -> None:
            raise RuntimeError("no")

        self.sweep.run_steps("small", [broken, lambda: done.append("next")])
        self.assertEqual(done, ["next"])
        self.assertEqual(self.results.rows()[0]["step"], "error")


class PiTasksTest(TempTest):
    def test_right_totals_are_recognised(self) -> None:
        totals = iter(["88", "100"])

        def fake(command: list[str], *, cwd: Path, **options: Any
                 ) -> subprocess.CompletedProcess[str]:
            (cwd / "total.txt").write_text(next(totals))
            event = '{"type": "tool_execution_end", "toolName": "write", "isError": false}'
            return subprocess.CompletedProcess(command, 0, event, "")

        tasks = pi_tasks.run("http://api/v1", "small", 4096, self.top / "out",
                             program="pi", runner=fake)
        self.assertEqual([t["correct"] for t in tasks], [True, False])
        self.assertEqual(tasks[0]["tool_runs"], {"write": 1})
        self.assertTrue((self.top / "out" / "pi-task2.jsonl").exists())


class ToolScriptModelTest(unittest.TestCase):
    def test_an_alias_is_asked_for_as_local_and_a_file_name_as_itself(self) -> None:
        from stages import sweep
        self.assertEqual(sweep.tool_script_model("Inkling-2-Mini", "O:/m/Inkling-2-Mini.gguf"),
                         "Inkling-2-Mini")
        self.assertEqual(sweep.tool_script_model("NemoChonk-cuda", "O:/m/Nemo-Q4-00001.gguf"),
                         "local")
