"""The page check, on a small page that works and one with a syntax error.

Needs Playwright and Chrome, so it is in the slow set. No network is used.
"""
from __future__ import annotations

import json

from graders import shooter_check
from tests.support import SLOW, TempTest

WORKING = """<!DOCTYPE html><html><body><canvas></canvas><script>
window.gameState = {started: false, key: ''};
addEventListener('click', () => { window.gameState.started = true;
  document.body.requestPointerLock(); });
addEventListener('keydown', e => { window.gameState.key = e.key; });
fetch('https://example.invalid/x').catch(() => {});
</script></body></html>"""
BROKEN = "<!DOCTYPE html><html><body><script>function ( {</script></body></html>"


@SLOW
class PageCheckTest(TempTest):
    def test_working_page_and_broken_page(self) -> None:
        pages = [self.write("working/index.html", WORKING),
                 self.write("broken/index.html", BROKEN)]
        working, broken = shooter_check.check_files(pages)
        self.assertNotIn("check_failed", working)
        self.assertEqual(working["canvas"], 1)
        self.assertTrue(working["states"]["started"]["started"])
        self.assertEqual(working["states"]["after-r"]["key"], "r")
        self.assertEqual(working["blocked"], ["https://example.invalid/x"])
        self.assertEqual(broken["errors"], ["Function statements require a function name"])
        self.assertIsNone(broken["states"]["started"])
        saved = json.loads((self.top / "broken" / "check.json").read_text("utf-8"))
        self.assertEqual(saved["errors"], broken["errors"])
        self.assertTrue((self.top / "working" / "started.png").exists())
