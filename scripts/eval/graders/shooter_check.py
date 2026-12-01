"""Load generated games in headless Chrome and drive them with keys and clicks.

This runs the page's code in Chrome's sandbox: read it first. The page is served from a
made-up address; apart from Three.js 0.160.0 on unpkg every request and web socket is
blocked and listed. Pointer lock is simulated, because headless Chrome has none, and
rendering is in software so the graphics cards stay free. `check.json` and screenshots
are written beside each page. They record what happened; whether each requirement is
met is judged from them and from the code. Needs Playwright and Chrome.
"""
from __future__ import annotations

import json
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

PAGE = "http://game.test/index.html"
ALLOWED = "https://unpkg.com/three@0.160.0/"
BROWSER_FLAGS = ["--use-angle=swiftshader", "--enable-unsafe-swiftshader",
                 "--disable-gpu-vsync"]
POINTER_LOCK = """
(() => {
  let locked = null;
  Object.defineProperty(Document.prototype, 'pointerLockElement',
                        {configurable: true, get: () => locked});
  const changed = () => setTimeout(
    () => document.dispatchEvent(new Event('pointerlockchange')), 0);
  Element.prototype.requestPointerLock = function () {
    locked = this; changed(); return Promise.resolve();
  };
  Document.prototype.exitPointerLock = function () { locked = null; changed(); };
})();
"""


def state(page: Any) -> Any:
    return page.evaluate(
        "() => window.gameState ? JSON.parse(JSON.stringify(window.gameState)) : null")


def hold(page: Any, key: str, milliseconds: int) -> Any:
    page.keyboard.down(key)
    page.wait_for_timeout(milliseconds)
    page.keyboard.up(key)
    page.wait_for_timeout(300)
    return state(page)


def tap(page: Any, key: str, wait_ms: int) -> Any:
    page.keyboard.press(key)
    page.wait_for_timeout(wait_ms)
    return state(page)


def play(page: Any, shot: Callable[[str], None]) -> dict[str, Any]:
    """Drive the game and return the state after each action."""
    size = page.viewport_size
    states = {"before-click": state(page)}
    page.mouse.click(size["width"] / 2, size["height"] / 2)
    page.wait_for_timeout(1500)
    states["started"] = state(page)
    shot("started")
    for key in ("w", "a", "s", "d"):
        states[f"after-{key}"] = hold(page, key, 800)
    page.keyboard.down("Space")
    page.wait_for_timeout(200)
    states["jumping"] = state(page)
    page.keyboard.up("Space")
    page.wait_for_timeout(1500)
    states["landed"] = state(page)
    states["key-2"] = tap(page, "2", 400)
    states["key-1"] = tap(page, "1", 400)
    for _ in range(3):
        page.mouse.down()
        page.wait_for_timeout(150)
        page.mouse.up()
        page.wait_for_timeout(600)
    states["after-shots"] = state(page)
    states["long-forward"] = hold(page, "w", 8000)
    page.wait_for_timeout(15000)
    states["idle-15s"] = state(page)
    shot("later")
    states["after-r"] = tap(page, "r", 1500)
    return states


def check(browser: Any, source: Path) -> dict[str, Any]:
    errors: list[str] = []
    blocked: list[str] = []
    context = browser.new_context(viewport={"width": 1280, "height": 720})

    def route(handled: Any) -> None:
        url = handled.request.url
        if url == PAGE:
            handled.fulfill(body=source.read_bytes(),
                            content_type="text/html; charset=utf-8")
        elif url.startswith(ALLOWED):
            handled.continue_()
        else:
            if not url.endswith("/favicon.ico"):
                blocked.append(url[:200])
            handled.abort()

    def web_socket(opened: Any) -> None:
        blocked.append(opened.url[:200])
        opened.close()

    context.route("**/*", route)
    context.route_web_socket("**/*", web_socket)
    context.add_init_script(POINTER_LOCK)
    page = context.new_page()
    page.on("pageerror", lambda error: errors.append(str(error)[:300]))
    page.on("console", lambda m: errors.append(m.text[:300]) if m.type == "error" else None)
    result: dict[str, Any] = {}
    try:
        page.goto(PAGE, wait_until="load", timeout=60000)
        page.wait_for_timeout(3000)
        result["canvas"] = page.evaluate("() => document.querySelectorAll('canvas').length")
        result["states"] = play(
            page, lambda name: page.screenshot(path=source.with_name(f"{name}.png")))
    except Exception as error:
        result["check_failed"] = repr(error)[:400]
    finally:
        context.close()
    result.update(errors=list(dict.fromkeys(errors))[:20], error_count=len(errors),
                  blocked=list(dict.fromkeys(blocked)))
    source.with_name("check.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    return result


def check_files(sources: Sequence[Path]) -> list[dict[str, Any]]:
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError("install Playwright: see scripts/eval/requirements.txt") from error
    missing = [str(s) for s in sources if not s.is_file()]
    if missing:
        raise ValueError(f"no such page: {', '.join(missing)}")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel="chrome", chromium_sandbox=True,
                                             args=BROWSER_FLAGS)
        try:
            return [check(browser, source.resolve()) for source in sources]
        finally:
            browser.close()
