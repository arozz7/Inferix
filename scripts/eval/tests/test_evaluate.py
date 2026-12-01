"""The single entry: stages are explicit, and nothing runs model code by itself."""
from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import evaluate
from common import settings
from tests.support import TempTest

CONFIG = """
[server]
host = "127.0.0.1"
[logging]
log_dir = "logs"
[model]
model_idle_timeout_secs = 0
[[models]]
name = "small"
path = "small.gguf"
context_size = 4096
"""


class ArgumentTest(TempTest):
    def refused(self, *arguments: str) -> None:
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            evaluate.parser().parse_args(arguments)

    def test_models_must_be_named(self) -> None:
        self.refused("sweep", "--results", "run-1")
        self.refused("pack", "run", "--results", "run-1")

    def test_verify_needs_named_workspaces(self) -> None:
        self.refused("pack", "verify", "--results", "run-1")

    def test_a_results_name_is_required(self) -> None:
        self.refused("sweep", "small")

    def test_running_and_grading_are_separate_commands(self) -> None:
        for arguments in (("prompts", "--results", "r", "small"),
                          ("shooter", "run", "--results", "r", "--seed", "2", "small"),
                          ("shooter", "check", "index.html"),
                          ("blind", "--results", "blind-1", "run-1"),
                          ("grade", "debug", "fix.py"),
                          ("grade", "edge", "fetcher.py", "--tests", "t.py"),
                          ("grade", "refactor", "new.rs", "--results", "grade-1")):
            self.assertTrue(callable(evaluate.parser().parse_args(arguments).action))
        self.refused("shooter", "check")
        self.refused("grade", "refactor", "new.rs")

    def test_help_runs_in_isolated_mode_from_elsewhere(self) -> None:
        script = Path(evaluate.__file__)
        run = subprocess.run([sys.executable, "-I", "-B", str(script), "--help"], cwd=self.top,
                             capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("contamination", run.stdout)


class ManifestFirstTest(TempTest):
    def test_manifest_is_written_before_the_server_starts(self) -> None:
        self.write("repo/config.toml", CONFIG)
        local = settings.Settings(self.top / "repo", self.top / "results", (), None,
                                  self.top, self.top)
        seen: list[Any] = []

        @contextlib.contextmanager
        def started(server: Any) -> Iterator[Any]:
            manifest = server.results.folder / "manifest.json"
            seen.append(json.loads(manifest.read_text("utf-8")))
            yield server

        evaluate.run_stage(
            local, "sweep", "run-1", "config.toml", ["small"], seed=42,
            prepare=lambda server, results: ({"short": "hi"}, lambda model: None),
            running=started)
        self.assertEqual(list(seen[0]["models"]), ["small"])
        self.assertIn("pi", seen[0])

    def test_unknown_model_leaves_no_results_folder(self) -> None:
        self.write("repo/config.toml", CONFIG)
        local = settings.Settings(self.top / "repo", self.top / "results", (), None,
                                  self.top, self.top)
        with self.assertRaisesRegex(Exception, "other"):
            evaluate.run_stage(local, "sweep", "run-1", "config.toml", ["other"], seed=42,
                               prepare=lambda server, results: ({}, lambda model: None))
        self.assertFalse((self.top / "results" / "run-1").exists())
