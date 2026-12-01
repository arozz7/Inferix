"""The checks of a `fetch_all` module, and the local HTTP server they use.

Check names, order and limits are part of the grading rules in `prompts/rubric.md`.
"""
from __future__ import annotations

import collections
import dataclasses
import inspect
import socket
import threading
import time
import urllib.parse
from collections.abc import Callable
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from types import ModuleType
from typing import Any

BIG = "abcdefgh" * (5 * 1024 * 1024 // 8)
UNICODE_TEXT = "héllo wörld 世界 \U0001F600"


class Server(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 256

    def __init__(self) -> None:
        super().__init__(("127.0.0.1", 0), Handler)
        self.lock = threading.Lock()
        self.active = self.peak = 0
        self.paths: collections.Counter[str] = collections.Counter()
        threading.Thread(target=self.serve_forever, daemon=True).start()
        self.base = f"http://127.0.0.1:{self.server_address[1]}"

    def handle_error(self, request: Any, client_address: Any) -> None:
        pass  # clients that give up are expected


class Handler(BaseHTTPRequestHandler):
    server: Server

    def log_message(self, *args: Any) -> None:
        pass

    def do_GET(self) -> None:
        server = self.server
        with server.lock:
            server.active += 1
            server.peak = max(server.peak, server.active)
            server.paths[self.path] += 1
        status, body = 200, f"item {self.path}"
        if self.path.startswith("/item/"):
            time.sleep(0.001)
        elif self.path.startswith("/wait/"):
            time.sleep(0.3)
        elif self.path == "/silent":
            time.sleep(30)
        elif self.path == "/big":
            body = BIG
        elif self.path.startswith("/unicode"):
            body = UNICODE_TEXT
        elif self.path == "/missing":
            status = 404
        elif self.path == "/broken":
            status = 500
        data = body.encode("utf-8")
        with server.lock:
            server.active -= 1  # before the reply, so a quick next request cannot overlap
        labelled = self.path == "/unicode-labelled"
        self.send_response(status)
        self.send_header("Content-Type",
                         "text/plain; charset=utf-8" if labelled else "text/plain")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def expect(condition: object, message: object) -> None:
    if not condition:
        raise AssertionError(message)


def good(result: Any, url: str, base: str) -> None:
    path = url[len(base):]
    expect(result[url].ok, f"{path}: {result[url].error[:200]}")
    expect(result[url].text == f"item {path}", f"{path}: wrong text")


def failed(result: Any, url: str) -> None:
    expect(url in result, f"no result for {url}")
    expect(result[url].ok is False, f"{url}: reported ok")
    expect(bool(result[url].error), f"{url}: no error message")


def check_empty(m: ModuleType, s: Server) -> None:
    expect(m.fetch_all([]) == {}, "not {}")
    expect(m.fetch_all([], cache={}) == {}, "not {} with a cache")


def check_many(m: ModuleType, s: Server) -> None:
    urls = [f"{s.base}/item/{n}" for n in range(10000)]
    result = m.fetch_all(urls, max_parallel=8)
    expect(len(result) == len(urls), f"{len(result)} results")
    bad = [u for u in urls if not result[u].ok or result[u].text != f"item {u[len(s.base):]}"]
    expect(not bad, f"{len(bad)} wrong, first error: {bad and result[bad[0]].error[:200]}")
    expect(s.peak <= 8, f"{s.peak} requests at once")


def check_big(m: ModuleType, s: Server) -> None:
    url = f"{s.base}/big"
    result = m.fetch_all([url])
    expect(result[url].ok, result[url].error[:200])
    expect(result[url].text == BIG, f"got {len(result[url].text)} of {len(BIG)} characters")


def check_queue(m: ModuleType, s: Server) -> None:
    urls = [f"{s.base}/wait/{n}" for n in range(40)]
    result = m.fetch_all(urls, max_parallel=4, timeout_s=1.0)
    for url in urls:
        good(result, url, s.base)
    expect(s.peak <= 4, f"{s.peak} requests at once")


def check_unicode_path(m: ModuleType, s: Server) -> None:
    url = f"{s.base}/item/café/日本語"
    result = m.fetch_all([url])
    expect(url in result, "result not keyed by the original URL")
    expect(result[url].ok, result[url].error[:200])
    sent = list(s.paths)
    expect(len(sent) == 1 and sent[0].isascii()
           and urllib.parse.unquote(sent[0]) == "/item/café/日本語", f"server received {sent!r}")


def check_unicode_text(m: ModuleType, s: Server) -> None:
    urls = [f"{s.base}/unicode", f"{s.base}/unicode-labelled"]
    result = m.fetch_all(urls)
    for url in urls:
        expect(result[url].ok, result[url].error[:200])
        expect(result[url].text == UNICODE_TEXT, f"got {result[url].text!r}")


def check_silent(m: ModuleType, s: Server) -> None:
    silent, fine = f"{s.base}/silent", f"{s.base}/item/1"
    started = time.time()
    result = m.fetch_all([silent, fine], timeout_s=1.0)
    expect(time.time() - started < 6, f"took {time.time() - started:.1f} s")
    failed(result, silent)
    good(result, fine, s.base)


def check_isolation(m: ModuleType, s: Server) -> None:
    with socket.socket() as spare:
        spare.bind(("127.0.0.1", 0))
        closed = f"http://127.0.0.1:{spare.getsockname()[1]}/x"
    fine = f"{s.base}/item/1"
    bad = [f"{s.base}/missing", closed, "not a url"]
    result = m.fetch_all([bad[0], fine, *bad[1:]], timeout_s=5.0)
    for url in bad:
        failed(result, url)
    good(result, fine, s.base)


def check_cached(m: ModuleType, s: Server) -> None:
    url, cache = f"{s.base}/item/1", {}
    good(m.fetch_all([url], cache=cache), url, s.base)
    expect(cache.get(url) == "item /item/1", f"cache holds {cache!r}"[:200])
    good(m.fetch_all([url], cache=cache), url, s.base)
    expect(s.paths["/item/1"] == 1, f"{s.paths['/item/1']} requests")


def check_failure_not_cached(m: ModuleType, s: Server) -> None:
    url = f"{s.base}/broken"
    cache: dict[str, str] = {}
    for _ in range(2):
        failed(m.fetch_all([url], cache=cache), url)
        expect(url not in cache, "failure stored in the cache")
    expect(s.paths["/broken"] == 2, f"{s.paths['/broken']} requests for two calls")


def report_duplicate_requests(m: ModuleType, s: Server) -> None:
    url = f"{s.base}/item/1"
    m.fetch_all([url, url, url])
    expect(s.paths["/item/1"] == 1, f"{s.paths['/item/1']} requests")


def check_threads(m: ModuleType, s: Server) -> None:
    urls = [f"{s.base}/item/{n}" for n in range(50)]
    cache: dict[str, str] = {}
    problems: list[str] = []

    def work() -> None:
        try:
            for _ in range(5):
                result = m.fetch_all(urls, cache=cache)
                for url in urls:
                    good(result, url, s.base)
        except Exception as error:
            problems.append(repr(error)[:200])

    threads = [threading.Thread(target=work, daemon=True) for _ in range(4)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(60)
    expect(not any(t.is_alive() for t in threads), "a thread did not finish")
    expect(not problems, problems and problems[0])
    expect(cache == {u: f"item {u[len(s.base):]}" for u in urls}, "cache contents wrong")


CHECKS: list[Callable[[ModuleType, Server], None]] = [
    check_empty, check_many, check_big, check_queue, check_unicode_path, check_unicode_text,
    check_silent, check_isolation, check_cached, check_failure_not_cached, check_threads,
    report_duplicate_requests]
SCORED = 11  # the checks named check_*; the report_ one is listed only


def interface(module: ModuleType) -> None:
    result = module.FetchResult
    expect(dataclasses.is_dataclass(result), "FetchResult is not a dataclass")
    expect([f.name for f in dataclasses.fields(result)] == ["ok", "text", "error"],
           "FetchResult fields differ")
    expect(result.__dataclass_params__.frozen, "FetchResult is not frozen")
    parameters = inspect.signature(module.fetch_all).parameters
    expect(list(parameters) == ["urls", "max_parallel", "timeout_s", "cache"],
           f"parameters are {list(parameters)}")
    for name, default in (("max_parallel", 8), ("timeout_s", 5.0), ("cache", None)):
        expect(parameters[name].kind is inspect.Parameter.KEYWORD_ONLY,
               f"{name} is not keyword-only")
        expect(parameters[name].default == default, f"{name} default differs")
