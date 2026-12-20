"""The job stage asks each case in fresh conversations and records how each attempt did."""
from __future__ import annotations

import json
from typing import Any

from common import jobs
from common.results import Results
from stages import jobs as stage
from tests.support import TempTest

JOB = """
name = "memory"
role = "daily driver"
[[cases]]
id = "code"
batch = "A"
turns = ["Remember Blue-42.", "What is 45 times 12?", "What did I ask you to remember?"]
[[cases.checks]]
type = "contains"
all = ["blue-42"]
[[cases]]
id = "tool"
batch = "B"
turns = ["Edit the file."]
tools_json = '[{"type": "function", "function": {"name": "edit_file"}}]'
[[cases.checks]]
type = "tool_call"
name = "edit_file"
"""


class FakeServer:
    def __init__(self, replies: list[str], finish: str = "stop") -> None:
        self.replies, self.finish = list(replies), finish
        self.calls: list[dict[str, Any]] = []

    def loaded(self, model: str) -> None:
        pass

    def alive(self) -> bool:
        return True

    def chat(self, model: str, step: str, messages: list[dict[str, Any]], max_tokens: int,
             seed: int = 42, extra: dict[str, Any] | None = None) -> tuple[dict[str, Any], Any]:
        self.calls.append({"step": step, "messages": json.loads(json.dumps(messages)),
                           "seed": seed, "extra": extra})
        text = self.replies.pop(0) if self.replies else "Blue-42"
        message: dict[str, Any] = {"content": text, "reasoning_content": "hmm"}
        if extra:
            message["tool_calls"] = [{"function": {"name": "edit_file", "arguments": "{}"}}]
        return ({"wall_s": 1.0, "gen_n": 5, "decode_tps": 10.0, "finish": self.finish}, message)


class JobRunTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.write("jobs/memory.toml", JOB)
        self.jobs = jobs.load(self.top / "jobs")
        self.results = Results(self.top, "run-1")
        self.results.create()

    def run_stage(self, server: FakeServer, runs: int = 2) -> list[dict[str, Any]]:
        stage.JobRun(server, self.results, self.jobs, runs).check("small")  # type: ignore[arg-type]
        return [r for r in self.results.rows() if r["step"] == "case"]

    def test_each_attempt_is_a_fresh_conversation_with_its_own_seed(self) -> None:
        server = FakeServer([])
        rows = self.run_stage(server)
        self.assertEqual(len(rows), 4)
        first = [c for c in server.calls if c["step"] == "memory/code"]
        self.assertEqual([c["seed"] for c in first], [1, 1, 1, 2, 2, 2])
        self.assertEqual(len(first[2]["messages"]), 5)   # three user turns, two replies
        self.assertEqual(len(first[3]["messages"]), 1)   # run 2 starts again

    def test_memory_case_is_checked_on_the_last_reply_only(self) -> None:
        rows = self.run_stage(FakeServer(["ok", "540", "I forgot"] + ["x"] * 9), runs=1)
        self.assertFalse(rows[0]["passed"])
        rows = self.run_stage_again(FakeServer(["ok", "540", "Blue-42"]))
        self.assertTrue(rows[0]["passed"])

    def run_stage_again(self, server: FakeServer) -> list[dict[str, Any]]:
        self.results = Results(self.top, "run-2")
        self.results.create()
        return self.run_stage(server, runs=1)

    def test_tools_are_sent_and_the_call_is_checked(self) -> None:
        server = FakeServer([])
        rows = self.run_stage(server, runs=1)
        tool = next(r for r in rows if r["case"] == "tool")
        self.assertTrue(tool["passed"])
        self.assertEqual(server.calls[-1]["extra"]["tools"][0]["function"]["name"], "edit_file")

    def test_cut_off_reply_is_never_a_pass(self) -> None:
        rows = self.run_stage(FakeServer([], finish="length"), runs=1)
        self.assertTrue(all(r["cut_off"] and not r["passed"] for r in rows))

    def test_replies_are_saved(self) -> None:
        self.run_stage(FakeServer([]), runs=1)
        saved = self.results.folder / "small" / "memory" / "code.1.reply.md"
        self.assertEqual(saved.read_text("utf-8"), "Blue-42")


class RegradeTest(JobRunTest):
    def test_regrade_uses_the_current_checks_on_saved_replies(self) -> None:
        self.run_stage(FakeServer(["ok", "540", "I forgot"] + ["x"] * 9), runs=1)
        first = [r for r in self.results.rows() if r["step"] == "case" and r["case"] == "code"]
        self.assertFalse(first[0]["passed"])
        (self.results.folder / "small" / "memory" / "code.1.reply.md").write_text("Blue-42")
        again = jobs.regrade(self.results, self.jobs)
        code = next(r for r in again if r["step"] == "case" and r["case"] == "code")
        self.assertTrue(code["passed"])
        self.assertTrue((self.results.folder / "small" / "memory" / "tool.1.tools.json").exists())

    def test_cut_off_rows_stay_failed_when_regraded(self) -> None:
        self.run_stage(FakeServer([], finish="length"), runs=1)
        again = [r for r in jobs.regrade(self.results, self.jobs) if r["step"] == "case"]
        self.assertFalse(any(r["passed"] for r in again))
