"""Check a model's rewrite of `try_parse_tool_call` in copies, never in the working tree.

This compiles and runs the code: read it first, and do not run it during GPU timings.
The old code comes from a fixed commit, so the check keeps working when the parser on
`main` changes. A copy of that commit gets the new function for its tests and lint, and
a small crate runs old and new side by side. Needs cargo with the dependencies cached.
"""
from __future__ import annotations

import io
import json
import os
import re
import shutil
import subprocess
import tarfile
from pathlib import Path
from typing import Any

from stages import prompts

COMMIT = "6828064"
SOURCE = "src/server/stream_parser.rs"
START = "/// Try to parse a tool call JSON buffer"
DIFF_MAIN = Path(__file__).with_name("refactor_diff_main.rs")
CARGO_LIMIT_S = 1800
CARGO_TOML = """[package]
name = "refactor-diff"
version = "0.0.0"
edition = "2021"

[dependencies]
serde_json = "1"
tracing = "0.1"
tracing-subscriber = "0.3"

[workspace]
"""


def block(text: str, start: str) -> str:
    """The item beginning at `start`, up to the closing brace in column 0."""
    at = text.index(start)
    return text[at:text.index("\n}\n", at) + 3]


def committed_source(repo: Path) -> str:
    shown = subprocess.run(["git", "-C", str(repo), "show", f"{COMMIT}:{SOURCE}"],
                           capture_output=True, check=True)
    return shown.stdout.decode("utf-8").replace("\r\n", "\n")


def clean_copy(repo: Path, work: Path) -> Path:
    """The tracked files of the commit, unpacked once into the work folder."""
    copy = work / f"copy-{COMMIT}"
    if not copy.exists():
        archive = subprocess.run(["git", "-C", str(repo), "archive", COMMIT],
                                 capture_output=True, check=True).stdout
        with tarfile.open(fileobj=io.BytesIO(archive)) as files:
            files.extractall(copy, filter="data")
    if (copy / "config.toml").exists():
        raise RuntimeError("the commit holds config.toml: it must not be copied")
    return copy


def cargo(arguments: list[str], folder: Path, target: Path
          ) -> subprocess.CompletedProcess[str]:
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR="never")
    return subprocess.run(["cargo", *arguments], cwd=folder, env=environment,
                          capture_output=True, text=True, errors="replace",
                          timeout=CARGO_LIMIT_S)


def in_copy(copy: Path, target: Path, source: str, candidate: str) -> dict[str, Any]:
    """The repository's own parser tests and lint with the new code in place."""
    path = copy / SOURCE
    path.write_text(source.replace(block(source, START), candidate), encoding="utf-8",
                    newline="\n")
    try:
        tests = cargo(["test", "--offline", "stream_parser"], copy, target)
        counts = re.findall(r"test result: \w+\. (\d+) passed; (\d+) failed", tests.stdout)
        lint = cargo(["clippy", "--offline", "--all-targets", "--", "-D", "warnings"], copy,
                     target)
    finally:
        path.write_text(source, encoding="utf-8", newline="\n")
    return {"compiles": bool(counts),
            "tests_passed": sum(int(p) for p, _ in counts),
            "tests_failed": sum(int(f) for _, f in counts),
            "test_output": "" if tests.returncode == 0 else
            (tests.stderr + tests.stdout)[-3000:],
            "clippy_clean": lint.returncode == 0,
            "clippy_output": "" if lint.returncode == 0 else lint.stderr[-3000:]}


def side_by_side(copy: Path, work: Path, source: str, candidate: str) -> dict[str, Any]:
    crate = work / "diff"
    (crate / "src").mkdir(parents=True, exist_ok=True)
    (crate / "Cargo.toml").write_text(CARGO_TOML, encoding="utf-8")
    shutil.copy(copy / "Cargo.lock", crate / "Cargo.lock")
    enum = block(source, "/// Events emitted by")
    helpers = source[source.index("/// Find `\"key\"` in `buf`"):source.index(START)]
    exposed = re.sub(r"(?m)^fn ", "pub fn ", helpers)
    (crate / "src/shared.rs").write_text(f"#![allow(dead_code)]\n{enum}\n{exposed}",
                                         encoding="utf-8")
    for name, code in (("original", block(source, START)), ("candidate", candidate)):
        code, count = re.subn(r"(?m)^(pub(\([a-z]+\))? )?fn try_parse_tool_call",
                              "pub fn try_parse_tool_call", code)
        if count != 1:
            raise ValueError(f"{name}: try_parse_tool_call not found once")
        (crate / f"src/{name}.rs").write_text(f"use crate::shared::*;\n\n{code}",
                                              encoding="utf-8")
    shutil.copy(DIFF_MAIN, crate / "src/main.rs")
    run = cargo(["run", "--offline", "--release", "--quiet"], crate, work / "target")
    if run.returncode:
        return {"error": run.stderr[-3000:]}
    return json.loads(run.stdout)


def function_lengths(candidate: str, out: Path) -> dict[str, int]:
    """Lines per top-level function after rustfmt; the formatted code is kept in `out`."""
    path = out / "formatted.rs"
    path.write_text(candidate, encoding="utf-8", newline="\n")
    subprocess.run(["rustfmt", "--edition", "2021", str(path)], capture_output=True,
                   check=True)
    lengths: dict[str, int] = {}
    name, start = None, 0
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines()):
        match = re.match(r"(?:pub(?:\([a-z]+\))? )?fn (\w+)", line)
        if match:
            name, start = match[1], number
        if name and (line == "}" or (number == start and line.endswith("}"))):
            lengths[name], name = number - start + 1, None
    return lengths


def grade(repo: Path, code: Path, work: Path, out: Path) -> dict[str, Any]:
    """Grade the new code in `code` and write `grade.json` into `out`."""
    candidate = code.read_text(encoding="utf-8").replace("\r\n", "\n").rstrip() + "\n"
    source = committed_source(repo)
    if block(source, START).strip() not in prompts.texts()["refactor"]:
        raise RuntimeError(f"the refactor prompt differs from the code of {COMMIT}")
    work.mkdir(parents=True, exist_ok=True)
    out.mkdir(parents=True, exist_ok=True)
    copy = clean_copy(repo, work)
    report: dict[str, Any] = {
        "repository_copy": in_copy(copy, work / "target", source, candidate)}
    if report["repository_copy"]["compiles"]:
        report["side_by_side"] = side_by_side(copy, work, source, candidate)
        report["function_lengths"] = function_lengths(candidate, out)
    (out / "grade.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    return report
