"""Capability notes become a capability file and a page: the vocabulary and licence words
are checked, order is rank, and nothing private gets out."""
from __future__ import annotations

import copy
import unittest
from typing import Any

from common import capabilities


def notes() -> dict[str, Any]:
    return {"capability": {
        "image.edit": {
            "description": "Change one thing in a picture and keep the rest.",
            "candidates": [
                {"model": "flux2-klein-4b", "licence": "commercial", "seconds": 5,
                 "basis": "blind test, 9 edits", "settings": {"steps": 4},
                 "strengths": ["fast"], "caveats": ["adds shine"]},
                {"model": "qwen21-turbo", "licence": "research-personal", "seconds": 11,
                 "basis": "blind test, 9 edits"},
            ]},
        "image.generate": {
            "description": "A new picture from words.",
            "candidates": [{"model": "qwen-image-2512", "licence": "commercial",
                            "basis": "blind rounds 1 and 2"}]},
    }}


class BuildTest(unittest.TestCase):
    def test_order_in_the_notes_is_the_rank(self) -> None:
        data = capabilities.build(notes(), "2026-12-20")

        edit = data["capabilities"]["image.edit"]["candidates"]
        self.assertEqual([c["model"] for c in edit], ["flux2-klein-4b", "qwen21-turbo"])
        self.assertEqual([c["rank"] for c in edit], [1, 2])
        self.assertEqual(data["schema"], 1)
        self.assertEqual(data["generated"], "2026-12-20")

    def test_optional_fields_are_kept_and_missing_ones_stay_out(self) -> None:
        data = capabilities.build(notes(), "2026-12-20")
        first, second = data["capabilities"]["image.edit"]["candidates"]

        self.assertEqual(first["settings"], {"steps": 4})
        self.assertEqual(first["caveats"], ["adds shine"])
        self.assertEqual(first["seconds"], 5)
        self.assertNotIn("settings", second)
        self.assertNotIn("strengths", second)

    def test_a_capability_outside_the_vocabulary_is_refused(self) -> None:
        bad = notes()
        bad["capability"]["image.dance"] = bad["capability"]["image.edit"]

        with self.assertRaisesRegex(capabilities.CapabilityError, "image.dance"):
            capabilities.build(bad, "2026-12-20")

    def test_a_licence_outside_the_categories_is_refused(self) -> None:
        bad = copy.deepcopy(notes())
        bad["capability"]["image.edit"]["candidates"][0]["licence"] = "free"

        with self.assertRaisesRegex(capabilities.CapabilityError, "licence"):
            capabilities.build(bad, "2026-12-20")

    def test_a_candidate_needs_a_basis(self) -> None:
        bad = copy.deepcopy(notes())
        del bad["capability"]["image.edit"]["candidates"][1]["basis"]

        with self.assertRaisesRegex(capabilities.CapabilityError, "basis"):
            capabilities.build(bad, "2026-12-20")

    def test_a_model_may_appear_once_per_capability(self) -> None:
        bad = copy.deepcopy(notes())
        candidates = bad["capability"]["image.edit"]["candidates"]
        candidates.append(dict(candidates[0]))

        with self.assertRaisesRegex(capabilities.CapabilityError, "twice"):
            capabilities.build(bad, "2026-12-20")

    def test_a_capability_without_candidates_is_refused(self) -> None:
        bad = copy.deepcopy(notes())
        bad["capability"]["image.edit"]["candidates"] = []

        with self.assertRaisesRegex(capabilities.CapabilityError, "no candidates"):
            capabilities.build(bad, "2026-12-20")

    def test_a_local_path_in_the_notes_is_refused(self) -> None:
        for private in ("J:/llama/models/x.gguf", "C:\\Users\\me\\x"):
            bad = copy.deepcopy(notes())
            bad["capability"]["image.edit"]["candidates"][0]["caveats"] = [private]

            with self.assertRaisesRegex(capabilities.CapabilityError, "path"):
                capabilities.build(bad, "2026-12-20")


class ShippedNotesTest(unittest.TestCase):
    def test_the_notes_in_the_repository_build(self) -> None:
        import tomllib

        from common import settings

        path = settings.EVAL_DIR / "capability-notes.toml"
        data = capabilities.build(tomllib.loads(path.read_text(encoding="utf-8")), "2026-12-20")

        self.assertIn("image.generate", data["capabilities"])
        self.assertTrue(all(c["candidates"] for c in data["capabilities"].values()))


class PageTest(unittest.TestCase):
    def test_the_page_has_a_table_per_capability_best_first(self) -> None:
        page = capabilities.render(capabilities.build(notes(), "2026-12-20"))

        self.assertIn("## image.edit", page)
        self.assertIn("## image.generate", page)
        self.assertLess(page.index("flux2-klein-4b"), page.index("qwen21-turbo"))
        self.assertIn("research-personal", page)
        self.assertIn("5 s", page)

    def test_a_missing_time_is_shown_as_unmeasured(self) -> None:
        page = capabilities.render(capabilities.build(notes(), "2026-12-20"))

        generate = page[page.index("## image.generate"):]
        self.assertIn("not measured", generate)


if __name__ == "__main__":
    unittest.main()
