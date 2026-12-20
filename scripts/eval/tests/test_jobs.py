"""Job files load strictly, and the summary reads rates, balance and instability."""
from __future__ import annotations

from typing import Any

from common import jobs
from tests.support import TempTest

JOB = """
name = "format"
role = "fast sub-agent"
[[cases]]
id = "one"
batch = "A"
turns = ["Say hi."]
[[cases.checks]]
type = "max_words"
n = 5
"""


def row(model: str, job: str, batch: str, passed: bool, **extra: Any) -> dict[str, Any]:
    return {"step": "case", "model": model, "job": job, "batch": batch, "passed": passed, **extra}


class JobsTest(TempTest):
    def test_job_file_loads(self) -> None:
        self.write("format.toml", JOB)
        (job,) = jobs.load(self.top)
        self.assertEqual((job.name, job.role, job.cases[0].turns), ("format", "fast sub-agent",
                                                                  ("Say hi.",)))

    def test_bad_batch_checks_or_ids_are_refused(self) -> None:
        self.write("a.toml", JOB.replace('batch = "A"', 'batch = "C"'))
        with self.assertRaises(ValueError):
            jobs.load(self.top)
        self.write("a.toml", JOB.replace("[[cases.checks]]\ntype = \"max_words\"\nn = 5\n", ""))
        with self.assertRaises(ValueError):
            jobs.load(self.top)
        self.write("a.toml", JOB + JOB[JOB.index("[[cases]]"):])
        with self.assertRaises(ValueError):
            jobs.load(self.top)

    def test_unknown_job_name_is_refused(self) -> None:
        self.write("format.toml", JOB)
        with self.assertRaises(ValueError):
            jobs.load(self.top, ["nope"])

    def test_always_no_looks_accurate_but_balanced_accuracy_says_50(self) -> None:
        rows = [row("m", "j", "A", False, label=True)] * 2 + \
               [row("m", "j", "A", True, label=False)] * 6
        accuracy, balanced, baseline = jobs.balanced_accuracy(rows)  # type: ignore[misc]
        self.assertEqual((accuracy, balanced, baseline), (0.75, 0.5, 0.75))

    def test_balanced_accuracy_needs_both_labels(self) -> None:
        self.assertIsNone(jobs.balanced_accuracy([row("m", "j", "A", True, label=False)]))

    def test_verdicts(self) -> None:
        cell = lambda p, t: {"passed": p, "total": t, "cut_off": 0}  # noqa: E731
        self.assertEqual(jobs.verdict({"A": cell(5, 5), "B": cell(4, 5)}), "good")
        self.assertEqual(jobs.verdict({"A": cell(3, 5), "B": cell(3, 5)}), "weak")
        self.assertEqual(jobs.verdict({"A": cell(5, 5), "B": cell(1, 5)}), "unsettled")
        self.assertEqual(jobs.verdict({"A": cell(5, 5)}), "incomplete")

    def test_report_lists_roles_of_good_jobs_only(self) -> None:
        self.write("format.toml", JOB)
        (job,) = jobs.load(self.top)
        rows = [row("m", "format", b, True, gen_n=100, wall_s=5.0) for b in "AB"] + \
               [row("m", "format", "A", True, gen_n=300, wall_s=9.0)] + \
               [row("m", "other", b, False) for b in "AB"]
        text = jobs.report(rows, [job])
        self.assertIn("| format | 2/2 | 1/1 | 0 | 100 | 5.0 | good |", text)
        self.assertIn("| other | 0/1 | 0/1 | 0 | - | - | weak |", text)
        self.assertIn("Looks fit for: fast sub-agent", text)


class BlindCasesTest(TempTest):
    def reply(self, model: str, text: str) -> None:
        self.write(f"run/{model}/narrative/scene.1.reply.md", text)
        self.write(f"run/{model}/narrative/scene.2.reply.md", "second run")

    def test_copies_are_shuffled_and_keyed_by_model(self) -> None:
        import json

        from graders import blind
        self.reply("big", "story by big")
        self.reply("small", "story by small")
        out = self.top / "blind"
        key = blind.copy_cases(out, [self.top / "run"], ["narrative"])
        self.assertEqual(sorted(key.values()), ["big", "small"])
        for name, model in key.items():
            self.assertEqual((out / name).read_text("utf-8"), f"story by {model}")
        saved = json.loads((self.top / "blind.key.json").read_text("utf-8"))
        self.assertEqual(saved, key)
        self.assertTrue(all(n.startswith("narrative-scene-") for n in key))

    def test_no_replies_is_an_error(self) -> None:
        from graders import blind
        with self.assertRaises(ValueError):
            blind.copy_cases(self.top / "blind", [self.top], ["narrative"])


class RolesTest(TempTest):
    def test_a_role_needs_all_of_its_jobs_good(self) -> None:
        roles = {"reasoning": "daily driver", "planning": "daily driver", "format": "fast"}
        self.assertEqual(jobs.fit_roles({"reasoning": "good", "planning": "weak",
                                         "format": "good"}, roles), ["fast"])
        self.assertEqual(jobs.fit_roles({"reasoning": "good", "planning": "good"}, roles),
                         ["daily driver"])
        self.assertEqual(jobs.fit_roles({}, roles), [])
