"""The job tests: each case is asked several times, in fresh conversations, and checked.

Replies and reasoning are saved under `<results>/<model>/<job>/`. Each attempt is one
`case` row with the check details, whether it passed and whether it was cut off (a cut-off
reply is never a pass). Nothing is graded by reading here; see `common/jobs.py` for the
report.
"""
from __future__ import annotations

import json
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from common.inferix import Inferix
from common.jobs import Case, Job
from common.results import Results
from graders import job_checks

FOLDER = Path(__file__).resolve().parent.parent / "prompts" / "jobs"
RUNS = 3


def case_texts(jobs: Sequence[Job]) -> dict[str, str]:
    """One text per case, so the run manifest hash changes when a case changes."""
    return {f"{job.name}/{case.id}": json.dumps(
        [case.messages, case.turns, case.checks, case.tools, case.label], sort_keys=True)
        for job in jobs for case in job.cases}


def converse(server: Inferix, model: str, step: str, case: Case,
             seed: int) -> tuple[list[dict[str, Any]], dict[str, Any], bool]:
    """Ask the case (all its user turns) and return the rows, the last message, cut-off."""
    messages = [dict(m) for m in case.messages]
    extra = {"tools": list(case.tools)} if case.tools else None
    rows: list[dict[str, Any]] = []
    message: dict[str, Any] = {}
    cut_off = False
    for turn in case.turns or (None,):
        if turn is not None:
            messages.append({"role": "user", "content": turn})
        args = (model, step, messages, case.max_tokens)
        row, message = (server.chat(*args, seed=seed, extra=extra) if extra
                        else server.chat(*args, seed=seed))
        rows.append(row)
        cut_off = cut_off or row.get("finish") == "length"
        messages.append({"role": "assistant", "content": message.get("content") or ""})
    return rows, message, cut_off


class JobRun:
    def __init__(self, server: Inferix, results: Results, jobs: Sequence[Job],
                 runs: int = RUNS) -> None:
        self.server, self.results, self.jobs, self.runs = server, results, jobs, runs

    def check(self, model: str) -> None:
        self.server.loaded(model)
        folder = self.results.model_folder(model)
        folder.mkdir()
        for job in self.jobs:
            (folder / job.name).mkdir()
            for case in job.cases:
                for run in range(1, self.runs + 1):
                    self._attempt(model, folder / job.name, job, case, run)

    def _attempt(self, model: str, folder: Path, job: Job, case: Case, run: int) -> None:
        step = f"{job.name}/{case.id}"
        try:
            rows, message, cut_off = converse(self.server, model, step, case, run)
        except Exception as error:
            self.results.record(model, "case-error", job=job.name, case=case.id, run=run,
                                error=repr(error)[:500])
            if not self.server.alive():
                raise
            return
        stem = f"{case.id}.{run}"
        reply = message.get("content") or ""
        (folder / f"{stem}.reply.md").write_text(reply, encoding="utf-8")
        (folder / f"{stem}.reasoning.txt").write_text(
            message.get("reasoning_content") or "", encoding="utf-8")
        calls = message.get("tool_calls") or []
        if calls:
            (folder / f"{stem}.tools.json").write_text(json.dumps(calls), encoding="utf-8")
        results = job_checks.run(case.checks, job_checks.Reply(
            reply, calls, "\n".join(case.turns)))
        self.results.record(
            model, "case", job=job.name, case=case.id, batch=case.batch, run=run,
            label=case.label, cut_off=cut_off, passed=not cut_off and all(ok for ok, _ in results),
            checks=[{"type": spec["type"], "ok": ok, "detail": detail}
                    for spec, (ok, detail) in zip(case.checks, results)],
            wall_s=round(sum(r["wall_s"] for r in rows), 1),
            gen_n=sum(r["gen_n"] for r in rows),
            decode_tps=rows[-1].get("decode_tps"))
