"""A test copy of Inferix: its own config, its own process, and requests to it.

The copy listens on 127.0.0.1 only, has no API key, no idle guard and its own logs.
Only the process tree started here is stopped.
"""
from __future__ import annotations

import contextlib
import ctypes
import json
import os
import re
import socket
import subprocess
import threading
import time
import tomllib
import urllib.error
import urllib.request
from collections.abc import Callable, Iterator, Sequence
from pathlib import Path
from typing import Any

from common.results import Results

REQUEST_LIMIT_S = 3 * 60 * 60
RUN_LIMIT_S = 6 * 60 * 60
START_LIMIT_S = 900
MIN_FREE_RAM_GIB = 8
LOG_LEVEL = "4"  # llama-server log level
FAILURE_MARKS = ("ErrorOutOfDeviceMemory", "OUT_OF_DEVICE_MEMORY", "DeviceLost",
                 "exceeds device buffer size limit")
Send = Callable[..., Any]


class ServerError(RuntimeError):
    """The test server cannot be used."""


class MemoryStatus(ctypes.Structure):
    _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong),
                *[(name, ctypes.c_ulonglong) for name in (
                    "total", "available", "page_total", "page_available",
                    "virtual_total", "virtual_available", "extended")]]


def free_ram_gib() -> float:
    status = MemoryStatus()
    status.length = ctypes.sizeof(status)
    ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status))
    return status.available / 2**30


def listening(port: int) -> bool:
    with socket.socket() as probe:
        return probe.connect_ex(("127.0.0.1", port)) == 0


def send(url: str, body: Any = None) -> Any:
    """JSON request, waiting while Inferix answers 503 during a model switch."""
    data = None if body is None else json.dumps(body).encode()
    deadline = time.time() + REQUEST_LIMIT_S
    while True:
        request = urllib.request.Request(url, data, {"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=REQUEST_LIMIT_S) as reply:
                return json.load(reply)
        except urllib.error.HTTPError as error:
            if error.code != 503 or time.time() > deadline:
                raise ServerError(f"HTTP {error.code}: {error.read()[:600]!r}") from error
        time.sleep(5)


def _holds_key(value: Any) -> bool:
    if isinstance(value, dict):
        return "api_key" in value or any(map(_holds_key, value.values()))
    return isinstance(value, list) and any(map(_holds_key, value))


def config_copy(text: str, log_dir: Path) -> str:
    """The config with local listening, no API key, no idle guard and its own logs."""
    text, count = re.subn(r'(?m)^(\s*host\s*=\s*)"[^"]*"', r'\g<1>"127.0.0.1"', text)
    if count != 1:
        raise ServerError("expected one `host` line in the config")
    text = re.sub(r"(?m)^[ \t]*api_key[ \t]*=.*(\n|$)", "", text)
    for key, value in (("model_idle_timeout_secs", "0"),
                       ("log_dir", f'"{log_dir.as_posix()}"')):
        text, count = re.subn(rf"(?m)^(\s*{key}\s*=\s*)[^#\r\n]*",
                              lambda match: match[1] + value + " ", text)
        if count != 1:
            raise ServerError(f"expected one `{key}` line in the config")
    checked = tomllib.loads(text)
    if checked["server"]["host"] != "127.0.0.1" or _holds_key(checked):
        raise ServerError("could not make a local copy of the config without its key")
    return text


class Inferix:
    def __init__(self, repo: Path, results: Results, config_name: str = "config.toml",
                 send: Send = send) -> None:
        self.repo = repo
        self.results = results
        self.config_name = config_name
        self.text = (repo / config_name).read_text(encoding="utf-8")
        self.config = tomllib.loads(self.text)
        self.models = {m["name"]: m for m in self.config.get("models", [])}
        self.media = {m["name"]: m for m in self.config.get("media", {}).get("models", [])}
        port = self.config["server"].get("port", 7432)
        backend = self.config.get("backend", {}).get("internal_port", 7433)
        self.ports: tuple[int, ...] = (port, backend)
        self.api = f"http://127.0.0.1:{port}"
        self.backend = f"http://127.0.0.1:{backend}"
        self.send = send
        self.process: subprocess.Popen[bytes] | None = None

    def require(self, wanted: Sequence[str]) -> None:
        unknown = [name for name in wanted
                   if name not in self.models and name not in self.media]
        if unknown:
            raise ServerError(f"not in {self.config_name}: {', '.join(unknown)}")

    def alive(self) -> bool:
        return self.process is not None and self.process.poll() is None

    def kill(self) -> None:
        if self.process is not None:
            subprocess.run(["taskkill", "/PID", str(self.process.pid), "/T", "/F"],
                           capture_output=True)

    @contextlib.contextmanager
    def running(self) -> Iterator[Inferix]:
        """Start the server, yield once it answers, and stop it afterwards."""
        if any(map(listening, self.ports)):
            raise ServerError("a server is already running: stop it first")
        binary = self.repo / "target" / "release" / "inferix.exe"
        if not binary.exists():
            raise ServerError(f"build it first (cargo build --release): {binary}")
        copy = self.results.folder / "config.toml"
        copy.write_text(config_copy(self.text, self.results.folder / "logs"), encoding="utf-8")
        environment = dict(os.environ, NO_COLOR="1", LLAMA_ARG_LOG_VERBOSITY=LOG_LEVEL)
        with open(self.results.folder / "inferix.log", "w", encoding="utf-8") as log:
            self.process = subprocess.Popen(
                [str(binary), "--config", str(copy), "serve"], cwd=self.repo,
                env=environment, stdout=log, stderr=subprocess.STDOUT)
            try:
                self._wait_until_ready()
                threading.Thread(target=self._watch, daemon=True).start()
                yield self
            finally:
                self.kill()
                time.sleep(5)
                self.results.record("-", "stopped",
                                    ports_in_use=[p for p in self.ports if listening(p)])

    def _wait_until_ready(self) -> None:
        deadline = time.time() + START_LIMIT_S
        while not (listening(self.ports[0])
                   and self.send(self.api + "/health")["status"] == "ok"):
            if not self.alive():
                raise ServerError("Inferix stopped during startup: see inferix.log")
            if time.time() > deadline:
                raise ServerError(f"not ready in {START_LIMIT_S} s")
            time.sleep(3)

    def _watch(self) -> None:
        """Stop everything on a GPU failure, low memory or the overall time limit."""
        started, position = time.time(), 0
        while self.alive():
            with open(self.results.folder / "inferix.log", encoding="utf-8",
                      errors="ignore") as log:
                log.seek(position)
                new = log.read()
                position = log.tell()
            mark = next((m for m in FAILURE_MARKS if m in new), None)
            if mark or free_ram_gib() < MIN_FREE_RAM_GIB or time.time() - started > RUN_LIMIT_S:
                self.results.record("-", "stopped-by-watchdog", mark=mark,
                                    free_ram_gib=round(free_ram_gib(), 1))
                self.kill()
                os._exit(3)
            time.sleep(5)

    def chat(self, model: str, step: str, messages: list[dict[str, Any]], max_tokens: int,
             seed: int = 42, extra: dict[str, Any] | None = None,
             ) -> tuple[dict[str, Any], dict[str, Any]]:
        """One reply: its timing row and the message. No sampling settings are sent;
        `extra` adds request fields such as `tools`."""
        started = time.time()
        reply = self.send(self.api + "/v1/chat/completions", {
            "model": model, "messages": messages, "max_tokens": max_tokens, "seed": seed,
            **(extra or {})})
        timings = reply["timings"]
        choice = reply["choices"][0]
        row = {"wall_s": round(time.time() - started, 1),
               "prompt_n": timings["prompt_n"], "cache_n": timings.get("cache_n"),
               "prefill_tps": round(timings["prompt_per_second"], 1),
               "gen_n": timings["predicted_n"],
               "decode_tps": round(timings["predicted_per_second"], 2),
               "finish": choice.get("finish_reason")}
        if "draft_n" in timings:
            row.update(draft_n=timings["draft_n"], draft_ok=timings.get("draft_n_accepted"))
        return row, choice["message"]

    def loaded(self, model: str) -> None:
        """Switch to `model` and confirm that its file is the one loaded."""
        started = time.time()
        self.chat(model, "warm-up",
                  [{"role": "user", "content": "Say hello in one sentence."}], 64)
        status = self.send(self.api + "/v1/admin/status")
        wanted = Path(self.models[model]["path"]).stem
        if status["model"] != wanted:
            raise ServerError(f"loaded {status['model']}, wanted {wanted}")
        self.results.record(model, "load", wall_s=round(time.time() - started, 1))
        self.gpu_memory(model, "memory-after-load")

    def gpu_memory(self, model: str, step: str) -> None:
        """Dedicated memory of llama-server by adapter, and NVIDIA use overall."""
        script = (
            "$id = (Get-Process llama-server -ErrorAction SilentlyContinue | "
            "Select-Object -First 1).Id; if ($id) { (Get-Counter "
            "\"\\GPU Process Memory(pid_${id}_*)\\Dedicated Usage\").CounterSamples | "
            "ForEach-Object { $_.CookedValue } }")
        values = _output(["powershell", "-NoProfile", "-Command", script]).split()
        nvidia = _output(["nvidia-smi", "--query-gpu=memory.used",
                          "--format=csv,noheader,nounits"]).strip()
        self.results.record(model, step, gpu_gib=sorted(
            (round(float(v) / 2**30, 2) for v in values if float(v) > 2**28), reverse=True),
            nvidia_used_mib=nvidia or None, free_ram_gib=round(free_ram_gib(), 1))


def _output(command: list[str]) -> str:
    """A command's output, or nothing where the tool is not installed."""
    try:
        return subprocess.run(command, capture_output=True, text=True, timeout=60).stdout
    except (OSError, subprocess.TimeoutExpired):
        return ""


Running = Callable[[Inferix], contextlib.AbstractContextManager[Inferix]]


def run_models(server: Inferix, models: Sequence[str], check: Callable[[str], None],
               running: Running = Inferix.running) -> None:
    """Start the server and run `check` for each model, recording failures."""
    server.require(models)
    with running(server):
        for model in models:
            try:
                check(model)
            except Exception as error:
                server.results.record(model, "model-failed", error=repr(error)[:500])
                if not server.alive():
                    raise
        server.results.record("-", "done")
