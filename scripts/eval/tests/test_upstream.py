"""The upstream check says which local files differ from the Hugging Face listing."""
from __future__ import annotations

import unittest

import upstream


class UpstreamTest(unittest.TestCase):
    def test_each_file_is_same_changed_or_not_listed(self) -> None:
        local = {"a.gguf": "1", "b.gguf": "2", "c.gguf": "3", "d.gguf": None}
        remote = {"a.gguf": "1", "b.gguf": "9", "c.gguf": "3"}
        self.assertEqual(upstream.compare(local, remote),
                         {"a.gguf": "same", "b.gguf": "changed", "c.gguf": "same",
                          "d.gguf": "no file"})

    def test_file_missing_upstream_is_not_listed(self) -> None:
        self.assertEqual(upstream.compare({"old.gguf": "1"}, {}), {"old.gguf": "not listed"})
