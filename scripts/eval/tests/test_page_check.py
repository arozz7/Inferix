"""The screenshot measures: blank pages, motion, and a real page in Chrome (slow)."""
from __future__ import annotations

import io
import shutil
import unittest

from PIL import Image

from graders import page_check
from tests.support import SLOW, TempTest


def png(colour: tuple[int, int, int], box: tuple[int, int, int, int] | None = None,
        box_colour: tuple[int, int, int] = (255, 255, 255)) -> bytes:
    image = Image.new("RGB", (320, 180), colour)
    if box:
        image.paste(Image.new("RGB", (box[2] - box[0], box[3] - box[1]), box_colour), box[:2])
    out = io.BytesIO()
    image.save(out, "PNG")
    return out.getvalue()


class ScreenshotMeasureTest(unittest.TestCase):
    def test_blank_page_has_one_colour(self) -> None:
        self.assertEqual(page_check.colour_count(png((10, 10, 10))), 1)
        self.assertGreater(page_check.colour_count(png((10, 10, 10), (0, 0, 160, 90))), 1)

    def test_identical_screenshots_have_not_moved(self) -> None:
        shot = png((0, 0, 0), (0, 0, 80, 45))
        self.assertEqual(page_check.moved_share(shot, shot), 0.0)

    def test_moved_share_is_the_changed_part(self) -> None:
        first = png((0, 0, 0), (0, 0, 160, 90))
        second = png((0, 0, 0), (160, 90, 320, 180))
        self.assertAlmostEqual(page_check.moved_share(first, second), 0.5, delta=0.05)

    def test_small_shade_changes_are_ignored(self) -> None:
        self.assertEqual(page_check.moved_share(png((100, 100, 100)), png((105, 100, 100))), 0.0)


@SLOW
@unittest.skipUnless(shutil.which("chrome") or shutil.which("google-chrome")
                     or __import__("os").path.exists(
                         r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                     "needs Chrome")
class ChromeTest(TempTest):
    def test_page_is_opened_measured_and_a_stray_request_is_blocked(self) -> None:
        page = self.write("p/index.html", """<!DOCTYPE html><html><body style="margin:0">
<canvas id=c></canvas><script>const c=document.getElementById('c');
c.width=innerWidth;c.height=innerHeight;const x=c.getContext('2d');
setInterval(()=>{x.clearRect(0,0,c.width,c.height);x.fillStyle='#09f';
x.fillRect((Date.now()/4)%(c.width-400),100,400,400)},40);
fetch('http://example.org/x').catch(()=>{});console.error('boom');</script></body></html>""")
        (result,) = page_check.check_files([page])
        desktop = result["desktop"]
        self.assertEqual(desktop["canvases"], 1)
        self.assertGreater(desktop["moved"], 0)
        self.assertEqual(desktop["error_count"] >= 1, True)
        self.assertIn("http://example.org/x", desktop["blocked"])
        self.assertTrue((page.parent / "desktop-2.png").exists())

    def test_error_that_appears_only_after_the_start_button_is_caught(self) -> None:
        page = self.write("g/index.html", """<!DOCTYPE html><html><body>
<button id=b>Start game</button><script>
document.getElementById('b').onclick=()=>{
  setInterval(()=>{ player.x += 1; }, 50);   // 'player' is never defined
};</script></body></html>""")
        (result,) = page_check.check_files([page])
        desktop = result["desktop"]
        self.assertEqual(desktop["play"]["clicked"], "Start game")
        self.assertGreaterEqual(desktop["play"]["error_count_after"], 1)
        self.assertIn("player is not defined", " ".join(desktop["play"]["errors_after"]))

    def test_page_without_a_start_control_is_still_used(self) -> None:
        page = self.write("s/index.html", "<!DOCTYPE html><html><body><p>hello</p></body></html>")
        (result,) = page_check.check_files([page])
        play = result["phone"]["play"]
        self.assertIsNone(play["clicked"])
        self.assertEqual(play["error_count_after"], 0)
