"""Open generated single-file pages in headless Chrome and record what they do.

For each page: console and page errors, blocked requests (the page may load only itself
and Three.js 0.160.0 from unpkg), canvases, text length, horizontal overflow, and two
screenshots a few seconds apart at desktop and phone size. From the screenshots: how
many colours the page uses and how much of it moved. `check.json` and the screenshots
are written beside each page. These record what happened; whether the page is good is
judged by looking at it. This runs the page's code in Chrome's sandbox: read it first.
Rendering is in software so the graphics cards stay free. Needs Playwright, Chrome
and Pillow.
"""
from __future__ import annotations

import io
import json
from collections.abc import Sequence
from pathlib import Path
from typing import Any

from PIL import Image, ImageChops

PAGE = "http://page.test/index.html"
ALLOWED = "https://unpkg.com/three@0.160.0/"
BROWSER_FLAGS = ["--use-angle=swiftshader", "--enable-unsafe-swiftshader",
                 "--disable-gpu-vsync"]
VIEWPORTS = {"desktop": (1280, 720), "phone": (390, 844)}
SETTLE_MS, GAP_MS = 2500, 3000
SMALL = (96, 54)
PLAY_KEYS = ["Enter", "Space", "ArrowRight", "ArrowUp", "KeyD", "KeyW", "ArrowLeft", "KeyA",
             "ArrowDown", "KeyS"]
START_WORDS = r"^\W*(start|play|begin|enter|launch|go|new game|resume|explore|continue)\b"
KEY_MS = 400
MOVED_TOLERANCE = 12      # a pixel moved when a colour channel changes by more than this


def colour_count(png: bytes) -> int:
    """Distinct colours in a small copy of the screenshot (1 means a blank page)."""
    image = Image.open(io.BytesIO(png)).convert("RGB").resize(SMALL)
    return len(set(image.getdata()))


def moved_share(first: bytes, second: bytes) -> float:
    """Share of pixels that changed between two screenshots, 0 to 1."""
    a = Image.open(io.BytesIO(first)).convert("RGB").resize(SMALL)
    b = Image.open(io.BytesIO(second)).convert("RGB").resize(SMALL)
    difference = ImageChops.difference(a, b)
    changed = sum(1 for pixel in difference.getdata() if max(pixel) > MOVED_TOLERANCE)
    return changed / (SMALL[0] * SMALL[1])


def start_control(page: Any) -> str | None:
    """Click the first visible button or link that reads like a start control."""
    import re
    controls = page.locator("button, a, [role=button], input[type=button], input[type=submit]")
    pattern = re.compile(START_WORDS, re.IGNORECASE)
    for control in controls.filter(has_text=pattern).all()[:5]:
        if control.is_visible():
            label = (control.inner_text() or "control").strip()[:40]
            try:
                control.click(timeout=2000)
            except Exception:
                continue
            return label
    return None


def play(page: Any, source: Path, name: str, size: tuple[int, int],
         errors: list[str]) -> dict[str, Any]:
    """Start the page the way a player would, then use it: click a start control, press
    the usual keys, drag across the middle and click. Errors that appear only now are
    counted apart, since many bugs show only once a game or a scene is running."""
    before = len(errors)
    label = start_control(page)
    if label is None:
        page.mouse.click(size[0] // 2, size[1] // 2)
    for key in PLAY_KEYS:
        page.keyboard.down(key)
        page.wait_for_timeout(KEY_MS)
        page.keyboard.up(key)
    middle = (size[0] // 2, size[1] // 2)
    page.mouse.move(*middle)
    page.mouse.down()
    page.mouse.move(middle[0] + size[0] // 5, middle[1] + size[1] // 8, steps=8)
    page.mouse.up()
    page.wait_for_timeout(GAP_MS)
    shot = page.screenshot(path=source.with_name(f"{name}-played.png"))
    return {"clicked": label, "colours_after": colour_count(shot),
            "errors_after": list(dict.fromkeys(errors[before:]))[:10],
            "error_count_after": len(errors) - before}


def check_viewport(browser: Any, source: Path, name: str, size: tuple[int, int]) -> dict[str, Any]:
    errors: list[str] = []
    blocked: list[str] = []
    context = browser.new_context(viewport={"width": size[0], "height": size[1]})

    def route(handled: Any) -> None:
        url = handled.request.url
        if url == PAGE:
            handled.fulfill(body=source.read_bytes(), content_type="text/html; charset=utf-8")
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
    page = context.new_page()
    page.on("pageerror", lambda error: errors.append(str(error)[:300]))
    page.on("console", lambda m: errors.append(m.text[:300]) if m.type == "error" else None)
    result: dict[str, Any] = {}
    try:
        page.goto(PAGE, wait_until="load", timeout=60000)
        page.wait_for_timeout(SETTLE_MS)
        first = page.screenshot(path=source.with_name(f"{name}-1.png"))
        page.wait_for_timeout(GAP_MS)
        second = page.screenshot(path=source.with_name(f"{name}-2.png"))
        result.update(
            colours=colour_count(first), moved=round(moved_share(first, second), 4),
            **page.evaluate("""() => ({
                canvases: document.querySelectorAll('canvas').length,
                text_chars: document.body ? document.body.innerText.length : 0,
                overflow_x: document.documentElement.scrollWidth > window.innerWidth + 1,
                game_state: window.gameState ? JSON.parse(JSON.stringify(window.gameState)) : null
            })"""))
        result["play"] = play(page, source, name, size, errors)
    except Exception as error:
        result["check_failed"] = repr(error)[:400]
    finally:
        context.close()
    result.update(errors=list(dict.fromkeys(errors))[:10], error_count=len(errors),
                  blocked=list(dict.fromkeys(blocked)))
    return result


def check(browser: Any, source: Path) -> dict[str, Any]:
    result = {name: check_viewport(browser, source, name, size)
              for name, size in VIEWPORTS.items()}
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
