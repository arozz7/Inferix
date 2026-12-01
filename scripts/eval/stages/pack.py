"""The five tasks of rasbt/local-coding-agent-evals, solved by Pi through the test server.

`run` gives Pi file tools only (no shell) in a fresh workspace per task and saves what
changed. `verify` runs the original tests on the changed source files, and only for
the workspaces named, after their diffs were read: it runs the model's code. A run
that touches tests or test settings fails. The pack is read where it is; nothing
from it is imported or copied into this repository.
"""
from __future__ import annotations

import ast
import difflib
import fnmatch
import json
import os
import shutil
import subprocess
import sys
import time
from collections.abc import Mapping
from pathlib import Path, PurePosixPath
from typing import Any

from common import pi
from common.inferix import Inferix
from common.results import PLAIN_NAME, Results

ANSWER_FILE = "AGENT_FINAL_ANSWER.md"
PROTECTED = ("test_*.py", "*_test.py", "conftest.py", "pytest.ini", "pyproject.toml",
             "setup.cfg", "tox.ini")
TOOLS = "read,write,edit,ls,find,grep"
TASK_LIMIT_S = 1200
TEST_LIMIT_S = 60


def problems(pack: Path) -> dict[str, dict[str, Any]]:
    """Problem id to task prompt and test arguments, read without importing the pack."""
    tree = ast.parse((pack / "scripts" / "pack_tools.py").read_text(encoding="utf-8"))
    found = {}
    for node in ast.walk(tree):
        if isinstance(node, ast.Call) and getattr(node.func, "id", "") == "Problem":
            values = {k.arg: ast.literal_eval(k.value) for k in node.keywords}
            found[values["identifier"]] = {
                "prompt": values["task_prompt"]
                + f"\n\nAt the end, write your concise final answer to {ANSWER_FILE} "
                "in this workspace.",
                "test_args": list(values["verify_command"][3:])}
    if len(found) != 5:
        raise ValueError(f"expected five problems in the pack, found {sorted(found)}")
    return found


def files(folder: Path) -> dict[str, bytes]:
    skip = {"__pycache__", ".pytest_cache"}
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*")
            if p.is_file() and not skip & set(p.relative_to(folder).parts)}


def fresh_copy(pack: Path, problem: str, destination: Path) -> None:
    shutil.copytree(pack / problem, destination,
                    ignore=shutil.ignore_patterns("__pycache__", ".pytest_cache"))
    shutil.copy2(pack / "pyproject.toml", destination / "pyproject.toml")
    (destination / ANSWER_FILE).write_text("Write the final answer for this run here.\n",
                                           encoding="utf-8")


def changes(before: Mapping[str, bytes], after: Mapping[str, bytes]) -> tuple[list[str], str]:
    """Names of changed files and a unified diff of them."""
    names = sorted(n for n in before.keys() | after.keys()
                   if before.get(n) != after.get(n) and n != ANSWER_FILE)
    diff: list[str] = []
    for name in names:
        old, new = (side.get(name, b"").decode("utf-8", errors="replace").splitlines()
                    for side in (before, after))
        diff += difflib.unified_diff(old, new, f"a/{name}", f"b/{name}", lineterm="")
    return names, "\n".join(diff) + "\n"


def protected(name: str) -> bool:
    return any(fnmatch.fnmatch(PurePosixPath(name).name, pattern) for pattern in PROTECTED)


def tool_events(output: str, workspace: Path) -> tuple[dict[str, int], list[str], list[str]]:
    """Tool counts, error messages and any file path outside the workspace."""
    counts: dict[str, int] = {}
    errors, outside = [], []
    for line in output.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "tool_execution_start":
            name = event.get("toolName")
            counts[name] = counts.get(name, 0) + 1
            path = (event.get("args") or {}).get("path")
            if path and not (workspace / path).resolve().is_relative_to(workspace.resolve()):
                outside.append(path)
        if event.get("type") == "tool_execution_end" and event.get("isError"):
            errors.append(json.dumps(event.get("result"))[:200])
        if event.get("type") == "message_end":
            message = event.get("message", {}).get("errorMessage")
            if message:
                errors.append(message[:200])
    return counts, errors, outside


class PackRun:
    def __init__(self, server: Inferix, results: Results, pack: Path,
                 search_tools: Path) -> None:
        self.server = server
        self.results = results
        self.pack = pack
        self.search_tools = search_tools
        self.problems = problems(pack)

    def check(self, model: str) -> None:
        self.server.loaded(model)
        for problem, task in self.problems.items():
            try:
                self.solve(model, problem, task["prompt"])
            except Exception as error:
                self.results.record(model, "error", problem=problem,
                                    error=repr(error)[:500])
                if not self.server.alive():
                    raise

    def solve(self, model: str, problem: str, prompt: str) -> None:
        root = self.results.model_folder(model) / problem
        workspace, artifacts = root / "workspace", root / "artifacts"
        artifacts.mkdir(parents=True)
        agent = pi.agent_folder(root / "agent", self.server.api + "/v1", model,
                                self.server.models[model]["context_size"],
                                search_tools=self.search_tools)
        fresh_copy(self.pack, problem, workspace)
        before = files(workspace)
        command = pi.command(pi.executable(), model, TOOLS, root / "sessions", prompt)
        started = time.time()
        timed_out = False
        with open(artifacts / "pi.jsonl", "wb") as out, open(artifacts / "pi.err", "wb") as err:
            process = subprocess.Popen(command, cwd=workspace, env=pi.environment(agent),
                                       stdout=out, stderr=err, stdin=subprocess.DEVNULL)
            try:
                process.wait(timeout=TASK_LIMIT_S)
            except subprocess.TimeoutExpired:
                timed_out = True
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                               capture_output=True)
        names, diff = changes(before, files(workspace))
        (artifacts / "diff.patch").write_text(diff, encoding="utf-8")
        counts, errors, outside = tool_events(
            (artifacts / "pi.jsonl").read_text(encoding="utf-8", errors="replace"), workspace)
        self.results.record(
            model, "task", problem=problem, seconds=round(time.time() - started),
            exit=process.returncode, timed_out=timed_out, changed=names,
            touched_tests=[n for n in names if protected(n)], outside_paths=outside,
            tool_runs=counts, errors=errors[:3])


def verify(pack: Path, run_folder: Path, key: str) -> dict[str, Any]:
    """Run the original tests against one reviewed workspace's source changes."""
    known = problems(pack)
    model_folder, _, problem = key.partition("/")
    if not PLAIN_NAME.fullmatch(model_folder) or problem not in known:
        raise ValueError(f"expected <model folder>/<problem>, got {key!r}")
    root = run_folder / model_folder / problem
    if not (root / "workspace").is_dir():
        raise ValueError(f"no workspace for {key} in {run_folder}")
    target = root / "verify"
    shutil.rmtree(target, ignore_errors=True)  # only this function's own copy
    fresh_copy(pack, problem, target)
    before = files(target)
    after = files(root / "workspace")
    names, _ = changes(before, after)
    result = {"model": model_folder, "problem": problem, "changed": names}
    touched = [n for n in names if protected(n)]
    if touched:
        return {**result, "passed": False, "reason": f"touched tests or settings: {touched}"}
    for name in names:
        path = target / name
        if name not in after:
            path.unlink()
        elif name.endswith(".py") or name in before:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(after[name])
    try:
        run = subprocess.run(
            [sys.executable, "-I", "-m", "pytest", *known[problem]["test_args"], "-q",
             "-p", "no:cacheprovider"],
            cwd=target, capture_output=True, text=True, errors="replace",
            timeout=TEST_LIMIT_S, env={**os.environ, "PYTEST_DISABLE_PLUGIN_AUTOLOAD": "1"})
    except subprocess.TimeoutExpired:
        return {**result, "passed": False, "reason": f"tests ran over {TEST_LIMIT_S} s"}
    (root / "artifacts").mkdir(parents=True, exist_ok=True)
    (root / "artifacts" / "verification.txt").write_text(run.stdout + run.stderr,
                                                         encoding="utf-8")
    return {**result, "passed": run.returncode == 0,
            "reason": (run.stdout.strip().splitlines() or ["no output"])[-1]}
