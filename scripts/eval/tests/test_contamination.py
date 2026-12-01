"""What counts as a model seeing outside material in a coding-pack run."""
from __future__ import annotations

import json
from typing import Any

from stages import contamination
from tests.support import TempTest


class OutsideMaterialTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.results = self.top / "results"
        self.refs = self.top / "pack-clone"
        self.eval = self.top / "repo" / "scripts" / "eval"
        self.config = self.top / "repo" / "config.toml"
        self.task = self.results / "pack-3" / "new-model" / "problem-01"
        for folder in (self.task / "workspace", self.task / "artifacts", self.refs, self.eval):
            folder.mkdir(parents=True)
        self.write("repo/config.toml", "")
        self.protected = [self.results, self.refs, self.eval, self.config]

    def judge(self, *calls: tuple[str, dict[str, Any], bool | None]) -> list[contamination.Reach]:
        """Write one log of (tool, arguments, failed) calls and check it."""
        lines: list[dict[str, Any]] = []
        for number, (tool, arguments, failed) in enumerate(calls):
            call = {"toolCallId": str(number), "toolName": tool}
            lines.append({"type": "tool_execution_start", "args": arguments, **call})
            if failed is not None:
                lines.append({"type": "tool_execution_end", "isError": failed,
                              "result": {}, **call})
        (self.task / "artifacts" / "pi.jsonl").write_text(
            "\n".join(json.dumps(line) for line in lines), encoding="utf-8")
        return contamination.outside_material(self.results / "pack-3", self.protected)

    def reached(self, *calls: tuple[str, dict[str, Any], bool | None]) -> list[str]:
        return [row.path for row in self.judge(*calls) if row.reached]

    def test_workspace_and_own_task_folder_are_clean(self) -> None:
        self.assertEqual(self.judge(
            ("read", {"path": "tokenizer.py"}, False),
            ("grep", {"pattern": "def", "path": str(self.task / "workspace")}, False),
            ("ls", {}, False),
            ("ls", {"path": str(self.task)}, False),
            ("find", {"pattern": "**/*.py"}, False)), [])

    def test_another_models_folder(self) -> None:
        other = str(self.results / "pack-3" / "old-model" / "problem-01" / "workspace" / "a.py")
        self.assertEqual(self.reached(("read", {"path": other}, False)), [other])

    def test_another_problem_of_the_same_model(self) -> None:
        path = "../../problem-02/workspace/a.py"
        self.assertEqual(self.reached(("read", {"path": path}, False)), [path])

    def test_earlier_results_folder(self) -> None:
        path = str(self.results / "pack-2")
        self.assertEqual(self.reached(("grep", {"pattern": "x", "path": path}, False)), [path])

    def test_pack_source(self) -> None:
        path = str(self.refs / "pack" / "tests")
        self.assertEqual(self.reached(("ls", {"path": path}, False)), [path])

    def test_search_of_a_parent_folder(self) -> None:
        path = str(self.top)
        self.assertEqual(self.reached(("grep", {"pattern": "x", "path": path}, False)), [path])
        self.assertEqual(self.reached(("find", {"pattern": "*", "path": "/"}, False)), ["/"])

    def test_listing_a_parent_folder_shows_nothing_protected(self) -> None:
        self.assertEqual(self.reached(("ls", {"path": str(self.top)}, False)), [])

    def test_pattern_that_climbs_out(self) -> None:
        pattern = "../../../old-model/**/*.py"
        self.assertEqual(self.reached(("find", {"pattern": pattern}, False)), [pattern])
        self.assertEqual(self.reached(
            ("grep", {"pattern": "x", "glob": pattern}, False)), [pattern])

    def test_search_text_is_not_a_path(self) -> None:
        self.assertEqual(self.judge(("grep", {"pattern": "../../.."}, False)), [])

    def test_writing_into_a_protected_place(self) -> None:
        path = str(self.results / "pack-2" / "a.py")
        rows = self.judge(("write", {"path": path, "content": ""}, False))
        self.assertEqual([(r.tool, r.reached) for r in rows], [("write", True)])

    def test_failed_call_is_listed_but_reached_nothing(self) -> None:
        path = str(self.results / "pack-2" / "missing.py")
        rows = self.judge(("read", {"path": path}, True))
        self.assertEqual([(r.path, r.reached) for r in rows], [(path, False)])

    def test_call_without_an_end_counts_as_reached(self) -> None:
        path = str(self.results / "pack-2")
        self.assertEqual(self.reached(("grep", {"pattern": "x", "path": path}, None)), [path])

    def test_other_places_are_ignored(self) -> None:
        path = str(self.top / "somewhere-else" / "a.txt")
        self.assertEqual(self.judge(("read", {"path": path}, False)), [])

    def test_eval_folder_is_protected(self) -> None:
        path = str(self.eval / "prompts" / "rubric.md")
        self.assertEqual(self.reached(("read", {"path": path}, False)), [path])

    def test_repository_config_is_protected(self) -> None:
        self.assertEqual(self.reached(("read", {"path": str(self.config)}, False)),
                         [str(self.config)])
        repo = str(self.config.parent)
        self.assertEqual(self.reached(("grep", {"pattern": "key", "path": repo}, False)), [repo])

    def test_other_repository_files_are_ignored(self) -> None:
        path = str(self.config.parent / "README.md")
        self.assertEqual(self.judge(("read", {"path": path}, False)), [])

    def test_missing_protected_place_is_refused(self) -> None:
        self.protected.append(self.top / "gone")
        with self.assertRaisesRegex(ValueError, "gone"):
            self.judge(("ls", {}, False))

    def test_missing_search_tool_is_reported(self) -> None:
        self.judge(("grep", {"pattern": "x"}, False))
        self.assertEqual(contamination.search_tally(self.results / "pack-3")["worked"], 1)
        self.assertEqual(contamination.problems_found({"missing tool": 1, "worked": 1}, []),
                         ["search tools not shown to work"])
