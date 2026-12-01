import threading
import urllib.parse
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass


@dataclass(frozen=True)
class FetchResult:
    ok: bool
    text: str
    error: str


_LOCK = threading.Lock()


def _one(url: str, timeout_s: float) -> FetchResult:
    try:
        safe = urllib.parse.quote(url, safe=":/?&=%#")
        with urllib.request.urlopen(safe, timeout=timeout_s) as reply:
            return FetchResult(True, reply.read().decode("utf-8"), "")
    except Exception as error:
        return FetchResult(False, "", repr(error))


def fetch_all(urls: list[str], *, max_parallel: int = 8, timeout_s: float = 5.0,
              cache: dict[str, str] | None = None) -> dict[str, FetchResult]:
    wanted = list(dict.fromkeys(urls))
    results, todo = {}, []
    for url in wanted:
        with _LOCK:
            hit = None if cache is None else cache.get(url)
        if hit is None:
            todo.append(url)
        else:
            results[url] = FetchResult(True, hit, "")
    if todo:
        with ThreadPoolExecutor(max_workers=max_parallel) as pool:
            for url, result in zip(todo, pool.map(lambda u: _one(u, timeout_s), todo)):
                results[url] = result
                if result.ok and cache is not None:
                    with _LOCK:
                        cache[url] = result.text
    return results
