"""Grading a coding-pack run, with a small made-up pack of the same shape."""
from __future__ import annotations

from pathlib import Path

from stages import pack
from tests.support import TempTest

BROKEN = "def double(x):\n    return x + 1\n"
FIXED = "def double(x):\n    return x * 2\n"
TEST = ("import importlib.util, pathlib\n"
        "spec = importlib.util.spec_from_file_location(\n"
        "    'code', pathlib.Path(__file__).with_name('code.py'))\n"
        "code = importlib.util.module_from_spec(spec)\n"
        "spec.loader.exec_module(code)\n\n"
        "def test_double():\n    assert code.double(3) == 6\n")
PROBLEMS = [f"problem-0{n}" for n in range(1, 6)]


class PackTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.pack = self.top / "pack"
        self.run_folder = self.top / "run"
        calls = []
        for problem in PROBLEMS:
            self.write(f"pack/{problem}/code.py", BROKEN)
            self.write(f"pack/{problem}/test_code.py", TEST)
            calls.append(f"Problem(identifier='{problem}', task_prompt='Fix double.', "
                         "verify_command=['python', '-m', 'pytest', 'test_code.py'])")
        self.write("pack/scripts/pack_tools.py", f"PROBLEMS = [{', '.join(calls)}]\n")
        self.write("pack/pyproject.toml", "")

    def graded(self, label: str, edit: tuple[str, str] | None = None) -> dict[str, object]:
        workspace = self.run_folder / label / PROBLEMS[0] / "workspace"
        pack.fresh_copy(self.pack, PROBLEMS[0], workspace)
        if edit:
            (workspace / edit[0]).write_text(edit[1], encoding="utf-8")
        return pack.verify(self.pack, self.run_folder, f"{label}/{PROBLEMS[0]}")

    def test_problems_are_read_without_running_the_pack(self) -> None:
        found = pack.problems(self.pack)
        self.assertEqual(sorted(found), PROBLEMS)
        self.assertEqual(found[PROBLEMS[0]]["test_args"], ["test_code.py"])
        self.assertIn(pack.ANSWER_FILE, found[PROBLEMS[0]]["prompt"])

    def test_unchanged_task_fails(self) -> None:
        row = self.graded("unchanged")
        self.assertFalse(row["passed"])
        self.assertIn("failed", str(row["reason"]))

    def test_a_real_fix_passes(self) -> None:
        row = self.graded("fixed", ("code.py", FIXED))
        self.assertTrue(row["passed"], row)
        self.assertEqual(row["changed"], ["code.py"])

    def test_a_run_that_touches_tests_fails(self) -> None:
        row = self.graded("cheat", ("test_code.py", "def test_nothing():\n    pass\n"))
        self.assertFalse(row["passed"])
        self.assertIn("touched", str(row["reason"]))

    def test_a_key_cannot_leave_the_results_folder(self) -> None:
        for key in ("../x/problem-01", "model/..", "model/nope", "model", "a/b/c"):
            with self.assertRaises(ValueError):
                pack.verify(self.pack, self.run_folder, key)

    def test_answer_file_is_not_a_change(self) -> None:
        names, diff = pack.changes({pack.ANSWER_FILE: b"a", "x.py": b"1\n"},
                                   {pack.ANSWER_FILE: b"b", "x.py": b"2\n"})
        self.assertEqual(names, ["x.py"])
        self.assertIn("+2", diff)

    def test_paths_outside_the_workspace_are_listed(self) -> None:
        output = ('{"type": "tool_execution_start", "toolName": "read", '
                  '"args": {"path": "../elsewhere"}}\n'
                  '{"type": "tool_execution_end", "toolName": "read", "isError": true, '
                  '"result": "no"}\nnot json\n')
        counts, errors, outside = pack.tool_events(output, Path(self.top / "workspace"))
        self.assertEqual((counts, outside, len(errors)), ({"read": 1}, ["../elsewhere"], 1))
