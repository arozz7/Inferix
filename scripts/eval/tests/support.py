"""Shared helpers for the tests: temporary folders and a slow-test marker."""
from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path

SLOW = unittest.skipUnless(os.environ.get("EVAL_SLOW") == "1", "slow: run test.ps1 -Slow")


class TempTest(unittest.TestCase):
    """A test with its own empty folder in `self.top`."""

    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        self.top = Path(folder.name).resolve()

    def write(self, name: str, text: str) -> Path:
        path = self.top / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path
