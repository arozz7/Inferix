"""Run the Pi coding agent in isolation: its own agent folder, no extensions, offline.

Pi's file tools are not confined to the working folder, and no shell is offered.
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
from pathlib import Path

REPLY_TOKENS = 32768


class PiError(Exception):
    """Pi cannot be run as the tests need it."""


def agent_folder(agent: Path, base_url: str, model: str, context: int,
                 search_tools: Path | None = None) -> Path:
    """A fresh agent folder that knows only the test server.

    Pass `search_tools` when grep or find is offered: Pi looks for rg and fd there.
    """
    agent.mkdir(parents=True)
    if search_tools is not None:
        for tool in ("rg", "fd"):
            if not any((search_tools / name).exists() for name in (tool, f"{tool}.exe")):
                raise PiError(f"{tool} not found in {search_tools}")
        shutil.copytree(search_tools, agent / "bin")
    entry = {"id": model, "reasoning": True, "input": ["text"],
             "contextWindow": context, "maxTokens": REPLY_TOKENS}
    provider = {"baseUrl": base_url, "api": "openai-completions", "apiKey": "none",
                "models": [entry]}
    (agent / "models.json").write_text(
        json.dumps({"providers": {"local-server": provider}}), encoding="utf-8")
    return agent


def executable() -> str:
    found = shutil.which("pi.cmd") or shutil.which("pi")
    if found is None:
        raise PiError("Pi is not installed or not on PATH")
    return found


def version() -> str:
    try:
        run = subprocess.run([executable(), "--version"], capture_output=True, text=True,
                             timeout=60)
    except (PiError, OSError, subprocess.TimeoutExpired):
        return "unknown"
    return (run.stdout + run.stderr).strip() or "unknown"


def command(program: str, model: str, tools: str, session_dir: Path, prompt: str,
            resume: bool = False) -> list[str]:
    again = ["-c"] if resume else []
    return [program, "--provider", "local-server", "--model", model, "--tools", tools,
            "--no-extensions", "--no-skills", "--no-context-files", "--no-prompt-templates",
            "--session-dir", str(session_dir), "--mode", "json", "-p", *again, prompt]


def environment(agent: Path) -> dict[str, str]:
    return {**os.environ, "PI_CODING_AGENT_DIR": str(agent), "PI_OFFLINE": "1"}
