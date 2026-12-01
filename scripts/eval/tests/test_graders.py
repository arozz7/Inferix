"""Each grader must pass a good solution and catch a flawed one.

Model code is run by these graders, so only the repository's own examples are used.
"""
from __future__ import annotations

import contextlib
import io
import shutil
import tempfile
import unittest
from pathlib import Path
from typing import Any

from common import settings
from graders import debug, edge_cases, refactor
from stages import prompts
from tests.support import SLOW, TempTest

FIXTURES = Path(__file__).parent / "fixtures"
FLAWS = {"check_many", "check_queue", "check_unicode_path", "check_failure_not_cached"}


class DebugGraderTest(unittest.TestCase):
    def test_a_good_fix_earns_all_three_points(self) -> None:
        report = debug.grade(FIXTURES / "debug_fix_good.py")
        self.assertEqual((report["coloured_points"], report["plain_points"]), (2, 1), report)

    def test_the_prompts_own_code_earns_the_plain_point_only(self) -> None:
        report = debug.grade(FIXTURES / "debug_fix_bad.py")
        self.assertEqual((report["coloured_points"], report["plain_points"]), (0, 1))

    def test_test_data_holds_no_local_path(self) -> None:
        self.assertNotRegex(" ".join(debug.FIRST + debug.LONGER), r"[A-Z]:/")


class EdgeGraderTest(TempTest):
    def copy(self, name: str) -> Path:
        shutil.copytree(FIXTURES / name, self.top / name)
        return self.top / name / "fetcher.py"

    def test_module_that_cannot_be_imported_scores_nothing(self) -> None:
        module = self.write("broken/fetcher.py", "def fetch_all(:\n")
        with contextlib.redirect_stdout(io.StringIO()):
            report = edge_cases.grade(module)
        self.assertEqual(report["score"], 0)
        self.assertNotIn("checks", report)

    def test_other_interface_scores_nothing(self) -> None:
        text = (FIXTURES / "edge_good" / "fetcher.py").read_text("utf-8")
        module = self.write("other/fetcher.py", text.replace("timeout_s: float = 5.0",
                                                            "timeout_s: float = 9.0"))
        report = edge_cases.grade(module)
        self.assertIn("timeout_s", report["interface"]["detail"])
        self.assertEqual(report["score"], 0)

    def test_outside_imports_are_listed(self) -> None:
        module = self.write("x.py", "import os\nimport requests\nfrom yarl import URL\n")
        self.assertEqual(edge_cases.outside_stdlib(module), ["requests", "yarl"])

    @SLOW
    def test_good_answer_passes_all_eleven(self) -> None:
        module = self.copy("edge_good")
        report = edge_cases.grade(module, module.with_name("test_fetcher.py"))
        self.assertEqual((report["passed"], report["score"]), (11, 10.0), report["checks"])
        self.assertTrue(report["own_tests"]["passed"], report["own_tests"])
        self.assertTrue((module.parent / "grade.json").exists())

    @SLOW
    def test_flawed_answer_fails_the_same_four_checks(self) -> None:
        report = edge_cases.grade(self.copy("edge_bad"))
        failed = {name for name, check in report["checks"].items()
                  if name.startswith("check_") and not check["passed"]}
        self.assertEqual((report["passed"], failed), (7, FLAWS))


class RefactorPromptTest(unittest.TestCase):
    def test_prompt_quotes_the_archived_function(self) -> None:
        source = refactor.committed_source(settings.REPO)
        function = refactor.block(source, refactor.START).strip()
        self.assertIn(function, prompts.texts()["refactor"])

    def test_block_ends_at_the_closing_brace_in_column_zero(self) -> None:
        text = "/// A\nfn a() {\n    {\n    }\n}\nfn b() {}\n"
        self.assertEqual(refactor.block(text, "/// A"), "/// A\nfn a() {\n    {\n    }\n}\n")


class RefactorLengthTest(TempTest):
    def test_function_lengths_are_counted_after_formatting(self) -> None:
        code = "fn a() { let _x = 1; }\npub(crate) fn b() {}\n"
        self.assertEqual(refactor.function_lengths(code, self.top), {"a": 3, "b": 1})


@SLOW
class RefactorGraderTest(unittest.TestCase):
    """Builds a copy of the repository with cargo, so it takes minutes."""

    reports: dict[str, Any] = {}

    @classmethod
    def setUpClass(cls) -> None:
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        cls.addClassCleanup(folder.cleanup)
        top = Path(folder.name)
        source = refactor.committed_source(settings.REPO)
        same = refactor.block(source, refactor.START)
        altered = same.replace("obj.len() <= 2", "obj.len() < 2")
        assert altered != same
        for name, code in (("same", same), ("altered", altered)):
            file = top / f"{name}.rs"
            file.write_text(code, encoding="utf-8", newline="\n")
            cls.reports[name] = refactor.grade(settings.REPO, file, top / "work", top / name)

    def test_unchanged_function_has_no_differences(self) -> None:
        report = self.reports["same"]
        self.assertTrue(report["repository_copy"]["compiles"], report)
        self.assertEqual(report["repository_copy"]["tests_failed"], 0)
        self.assertTrue(report["repository_copy"]["clippy_clean"])
        self.assertEqual(report["side_by_side"]["different_results"], 0)
        self.assertEqual(report["side_by_side"]["same_result_different_logs"], 0)

    def test_altered_function_is_caught(self) -> None:
        self.assertGreater(self.reports["altered"]["side_by_side"]["different_results"], 0)
