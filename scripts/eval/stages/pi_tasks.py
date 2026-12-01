"""Two small file tasks done by Pi through the test server, with read, write and edit."""
from __future__ import annotations

import collections
import json
import subprocess
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any

from common import pi

TOOLS = "read,write,edit"
TASK_LIMIT_S = 400
TASKS = [
    ("Read prices.txt and quantities.txt. Write total.txt containing only the sum of "
     "price times quantity over all items.", "88"),
    ("A new item arrived: add the line 'plum 7' to prices.txt and 'plum 3' to "
     "quantities.txt, then update total.txt. Use the edit tool for the two lists.", "109"),
]
FILES = {"prices.txt": "apple 3\npear 5\nfig 11\n",
         "quantities.txt": "apple 4\npear 2\nfig 6\n"}


def summarise(output: str) -> tuple[dict[str, int], list[str]]:
    """Tool counts and error messages from Pi's JSON output."""
    counts: collections.Counter[str] = collections.Counter()
    errors = []
    for line in output.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "tool_execution_end":
            counts[event.get("toolName")] += 1
            if event.get("isError"):
                errors.append(json.dumps(event.get("result"))[:200])
        if event.get("type") == "message_end":
            message = event.get("message", {}).get("errorMessage")
            if message:
                errors.append(message[:200])
    return dict(counts), errors


def run(base_url: str, model: str, context: int, out: Path, program: str | None = None,
        runner: Callable[..., Any] = subprocess.run) -> list[dict[str, Any]]:
    """Both tasks in one session. Each task's JSON output is saved in `out`."""
    out.mkdir(parents=True, exist_ok=True)
    program = program or pi.executable()
    rows = []
    with tempfile.TemporaryDirectory(prefix="pi-tasks-", ignore_cleanup_errors=True) as folder:
        root = Path(folder)
        agent = pi.agent_folder(root / "agent", base_url, model, context)
        work = root / "work"
        work.mkdir()
        for name, text in FILES.items():
            (work / name).write_text(text)
        for number, (task, expected) in enumerate(TASKS, 1):
            command = pi.command(program, model, TOOLS, root / "sessions", task,
                                 resume=number > 1)
            done = runner(command, cwd=work, env=pi.environment(agent), capture_output=True,
                          text=True, encoding="utf-8", stdin=subprocess.DEVNULL,
                          timeout=TASK_LIMIT_S)
            (out / f"pi-task{number}.jsonl").write_text(done.stdout, encoding="utf-8")
            counts, errors = summarise(done.stdout)
            total = work / "total.txt"
            got = total.read_text().strip() if total.exists() else None
            rows.append({"task": number, "exit": done.returncode, "total": got,
                         "correct": got == expected, "tool_runs": counts, "errors": errors})
    return rows
