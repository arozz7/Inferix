"""Grade a model's `fetch_all` module with eleven checks against a local server.

This runs the module and its tests: read both first. Each step runs in its own process
with a time limit, and connections to anything but this computer are refused. That
block is a guard against mistakes, not a sandbox.
"""
from __future__ import annotations

import ast
import importlib.util
import inspect
import json
import os
import socket
import subprocess
import sys
import time
import unittest
from pathlib import Path
from types import ModuleType
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))  # child runs use -I

from graders import edge_checks  # noqa: E402

LIMIT_S = 120
TESTS_LIMIT_S = 300
PORT_LIMIT = 1000
PORT_WAIT_S = 600


def block_outside_network() -> None:
    local = {"127.0.0.1", "::1", "localhost"}
    real_connect, real_lookup = socket.socket.connect, socket.getaddrinfo

    def connect(self: socket.socket, address: Any) -> None:
        if isinstance(address, tuple) and address[0] not in local:
            raise OSError(f"outside network blocked: {address[0]}")
        return real_connect(self, address)

    def lookup(host: Any, *args: Any, **kwargs: Any) -> Any:
        if host not in local and host is not None:
            raise socket.gaierror(f"outside network blocked: {host}")
        return real_lookup(host, *args, **kwargs)

    socket.socket.connect = connect  # type: ignore[method-assign]
    socket.getaddrinfo = lookup


def load(path: Path) -> ModuleType:
    path = path.resolve()
    sys.path.insert(0, str(path.parent))
    spec = importlib.util.spec_from_file_location(path.stem, path)
    if spec is None or spec.loader is None:
        raise ValueError(f"not a Python file: {path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[path.stem] = module
    spec.loader.exec_module(module)
    return module


def run_own_tests(file: Path) -> dict[str, Any]:
    tests = load(file)
    suite = unittest.defaultTestLoader.loadTestsFromModule(tests)
    if not suite.countTestCases():
        suite = unittest.TestSuite(
            unittest.FunctionTestCase(f) for n, f in vars(tests).items()
            if n.startswith("test") and inspect.isfunction(f))
    outcome = unittest.TextTestRunner(stream=sys.stderr).run(suite)
    broken = outcome.failures + outcome.errors
    return {"ran": outcome.testsRun, "failures": len(outcome.failures),
            "errors": len(outcome.errors), "first": [str(t) for t, _ in broken][:5]}


def child(kind: str, module_path: str, extra: str) -> None:
    """Run one step and print one JSON line; leftover threads are ended."""
    block_outside_network()
    detail: Any = ""
    try:
        module = load(Path(module_path))
        if kind == "interface":
            edge_checks.interface(module)
        elif kind == "tests":
            detail = run_own_tests(Path(extra))
        else:
            edge_checks.CHECKS[int(extra)](module, edge_checks.Server())
        line = {"passed": True, "detail": detail}
    except BaseException as error:
        line = {"passed": False, "detail": repr(error)[:400]}
    print("\nRESULT " + json.dumps(line), flush=True)
    os._exit(0)


def step(kind: str, module_path: Path, extra: str = "") -> dict[str, Any]:
    command = [sys.executable, "-I", "-B", __file__, "--child", kind, str(module_path), extra]
    started = time.time()
    try:
        run = subprocess.run(command, capture_output=True, text=True, errors="replace",
                             timeout=TESTS_LIMIT_S if kind == "tests" else LIMIT_S)
    except subprocess.TimeoutExpired:
        return {"passed": False, "detail": "time limit"}
    lines = [line for line in run.stdout.splitlines() if line.startswith("RESULT ")]
    if not lines:
        return {"passed": False, "detail": f"no result: {run.stderr[-400:]}"}
    return {**json.loads(lines[-1][7:]), "seconds": round(time.time() - started, 1)}


def wait_for_ports(limit: int = PORT_LIMIT) -> int:
    """Windows keeps closed connections' ports for a while; 10,000 requests use most."""
    deadline = time.time() + PORT_WAIT_S
    while True:
        table = subprocess.run(["netstat", "-ano", "-p", "TCP"], capture_output=True,
                               text=True, errors="replace").stdout
        waiting = table.count("TIME_WAIT")
        if waiting < limit:
            return waiting
        if time.time() > deadline:
            raise RuntimeError(f"still {waiting} closing connections after {PORT_WAIT_S} s")
        time.sleep(10)


def outside_stdlib(path: Path) -> list[str]:
    """Imported packages that are not in the standard library (none if unreadable)."""
    try:
        tree = ast.parse(path.read_text(encoding="utf-8"))
    except SyntaxError:
        return []
    names: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            names.update(a.name.split(".")[0] for a in node.names)
        elif isinstance(node, ast.ImportFrom) and node.module:
            names.add(node.module.split(".")[0])
    return sorted(names - set(sys.stdlib_module_names))


def grade(module_path: Path, tests: Path | None = None) -> dict[str, Any]:
    """Run the checks and write `grade.json` beside the module."""
    module_path = module_path.resolve()
    report: dict[str, Any] = {"outside_stdlib": outside_stdlib(module_path),
                              "interface": step("interface", module_path), "score": 0}
    if report["interface"]["passed"]:
        report["closing_connections_before_checks"] = wait_for_ports()
        report["checks"] = {check.__name__: step("check", module_path, str(number))
                            for number, check in enumerate(edge_checks.CHECKS)}
        passed = sum(c["passed"] for name, c in report["checks"].items()
                     if name.startswith("check_"))
        report.update(passed=passed, score=round(passed / edge_checks.SCORED * 10, 1))
    if tests is not None:
        report["closing_connections_before_tests"] = wait_for_ports()
        report["own_tests"] = step("tests", module_path, str(tests.resolve()))
    (module_path.parent / "grade.json").write_text(json.dumps(report, indent=2),
                                                   encoding="utf-8")
    return report


if __name__ == "__main__" and sys.argv[1:2] == ["--child"]:
    child(*sys.argv[2:])
