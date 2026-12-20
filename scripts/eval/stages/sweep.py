"""Speed, recall, tool calls and two Pi tasks for each configured model.

Per model: short replies (speed), one long prompt at half the context and one near
the end of it, each with three planted codewords, a follow-up (cache reuse),
smoke-tools.ps1 and the two Pi file tasks. Requests carry no sampling settings, so
each model's own defaults apply.
"""
from __future__ import annotations

import statistics
import subprocess
import time
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

from common.inferix import Inferix
from common.results import Results
from stages import corpus, pi_tasks

SHORT_PROMPTS = [
    "Write a Rust function that parses an INI file into nested hash maps.",
    "Write a Python class for an LRU cache with a time limit per entry, with tests.",
    "Write a TypeScript function that debounces an async call and cancels stale results.",
    "Explain how a hash map handles collisions, with the trade-offs of two methods.",
    "Describe how to find the cause of a slow database query, step by step.",
    "Explain what a race condition is and give a realistic example from a web server.",
]
SHORT_TOKENS = 600
LONG_TOKENS = 6000
FOLLOWUP_TOKENS = 600
FULL_MARGIN = 8000
SCRIPT_LIMIT_S = 3600
FOLLOWUP = "Which of those codewords was for the release channel?"
DASHES = {code: "-" for code in [*range(0x2010, 0x2016), 0x2212]}


def normal(text: str | None) -> str:
    return (text or "").translate(DASHES).lower()


def tool_script_model(name: str, path: str) -> str:
    """The model name to give the tool script. Inferix tells loaded models apart by file
    name, so a config entry whose name is not its file's name is asked for as `local`
    (the model that was just loaded)."""
    return name if Path(path).stem == name else "local"


class Sweep:
    def __init__(self, server: Inferix, results: Results, corpus_root: Path,
                 crates: Sequence[str] | None = None) -> None:
        self.server = server
        self.results = results
        self.corpus_root = corpus_root
        self.crates = list(crates or corpus.listed())
        # Found at the start, so a missing crate stops the run before any model loads.
        self.sources = corpus.crate_files(corpus_root, self.crates)

    def prompts(self) -> dict[str, str]:
        """The fixed texts a run depends on, for its manifest."""
        return {"short": "\n".join(SHORT_PROMPTS), "question": corpus.QUESTION,
                "follow-up": FOLLOWUP, "corpus-list": "\n".join(self.crates),
                "pi-tasks": "\n".join(task for task, _ in pi_tasks.TASKS)}

    def short_replies(self, model: str) -> None:
        rows = []
        for number, prompt in enumerate(SHORT_PROMPTS, 1):
            row, _ = self.server.chat(model, "short", [{"role": "user", "content": prompt}],
                                      SHORT_TOKENS, seed=number)
            self.results.record(model, f"short-{number}", **row)
            rows.append(row)
        speeds = [row["decode_tps"] for row in rows]
        self.results.record(model, "short-summary",
                            decode_median=round(statistics.median(speeds), 2),
                            decode_low=min(speeds), decode_high=max(speeds))

    def _prompt(self, depth: int, seed: str) -> tuple[str, list[str]]:
        def tokenize(text: str) -> list[int]:
            return self.server.send(self.server.backend + "/tokenize",
                                    {"content": text})["tokens"]

        def detokenize(tokens: list[int]) -> str:
            return self.server.send(self.server.backend + "/detokenize",
                                    {"tokens": tokens})["content"]

        return corpus.long_prompt(self.sources, self.corpus_root, depth, seed,
                                  tokenize, detokenize)

    def long_run(self, model: str, label: str, depth: int, follow_up: bool) -> None:
        prompt, words = self._prompt(depth, f"{model}-{label}")
        history: list[dict[str, Any]] = [{"role": "user", "content": prompt}]
        row, message = self.server.chat(model, label, history, LONG_TOKENS)
        answer = normal(message.get("content"))
        thought = normal(message.get("reasoning_content"))
        found = [normal(w) in answer for w in words]
        self.results.record(
            model, label, depth=depth, **row, found=sum(found), found_by_place=found,
            in_reasoning=sum(normal(w) in thought for w in words),
            inconclusive=row["finish"] == "length" and not all(found),
            answer=(message.get("content") or "")[:300])
        self.server.gpu_memory(model, f"memory-after-{label}")
        if not follow_up:
            return
        history += [message, {"role": "user", "content": FOLLOWUP}]
        row, message = self.server.chat(model, "follow-up", history, FOLLOWUP_TOKENS)
        self.results.record(model, "follow-up", **row,
                            correct=normal(words[1]) in normal(message.get("content")))

    def tools(self, model: str) -> None:
        started = time.time()
        asked = tool_script_model(model, self.server.models[model]["path"])
        script = self.server.repo / "scripts" / "deploy" / "smoke-tools.ps1"
        run = subprocess.run(
            ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(script),
             "-BaseUrl", self.server.api, "-Model", asked],
            capture_output=True, text=True, errors="replace", timeout=SCRIPT_LIMIT_S)
        output = (run.stdout + run.stderr).strip()
        self.results.record(model, "tool-script", exit=run.returncode,
                            seconds=round(time.time() - started),
                            lines=output.splitlines()[-8:])

    def pi_files(self, model: str) -> None:
        started = time.time()
        tasks = pi_tasks.run(self.server.api + "/v1", model,
                             self.server.models[model]["context_size"],
                             self.results.model_folder(model))
        self.results.record(model, "pi-tasks", seconds=round(time.time() - started),
                            correct=[t["correct"] for t in tasks],
                            errors=[e for t in tasks for e in t["errors"]][:3])

    def run_steps(self, model: str, steps: Sequence[Callable[[], None]]) -> None:
        """Run every step; one that fails is recorded while the server still runs."""
        for step in steps:
            try:
                step()
            except Exception as error:
                self.results.record(model, "error", error=repr(error)[:500])
                if not self.server.alive():
                    raise

    def check(self, model: str) -> None:
        context = self.server.models[model]["context_size"]
        self.server.loaded(model)
        self.run_steps(model, [
            lambda: self.short_replies(model),
            lambda: self.long_run(model, "half", context // 2, follow_up=False),
            lambda: self.long_run(model, "full", context - FULL_MARGIN, follow_up=True),
            lambda: self.tools(model),
            lambda: self.pi_files(model),
        ])
