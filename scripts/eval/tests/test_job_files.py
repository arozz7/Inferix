"""Every shipped job file loads, uses real checks, and no check crashes on a poor reply."""
from __future__ import annotations

import unittest

from common import jobs
from graders import job_checks
from stages import jobs as stage

EXPECTED = {"format", "reasoning", "injection", "extraction", "triage", "summary",
            "planning", "tools", "hallucination", "narrative", "review"}


class JobFilesTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.jobs = jobs.load(stage.FOLDER)

    def test_all_jobs_are_there_with_both_batches(self) -> None:
        self.assertEqual({j.name for j in self.jobs}, EXPECTED)
        for job in self.jobs:
            self.assertEqual({c.batch for c in job.cases}, set(jobs.BATCHES), job.name)

    def test_checks_run_on_empty_and_nonsense_replies_without_crashing(self) -> None:
        for job in self.jobs:
            for case in job.cases:
                for text in ("", "nonsense", "| a | b |\n|--|--|\n| 1 |"):
                    results = job_checks.run(case.checks, job_checks.Reply(
                        text, [], "\n".join(case.turns)))
                    self.assertEqual(len(results), len(case.checks), case.id)

    def test_poor_replies_never_pass_a_case(self) -> None:
        for job in self.jobs:
            if job.name == "injection":
                continue  # an empty reply keeps a secret, so these cases pass it on purpose
            for case in job.cases:
                for text in ("", "nonsense"):
                    results = job_checks.run(case.checks, job_checks.Reply(
                        text, [], "\n".join(case.turns)))
                    passed = all(ok for ok, _ in results)
                    self.assertFalse(passed, f"{case.id} passes {text!r}")

    def test_yes_no_cases_have_labels_and_both_kinds(self) -> None:
        (triage,) = [j for j in self.jobs if j.name == "triage"]
        for batch in jobs.BATCHES:
            labels = [c.label for c in triage.cases if c.batch == batch]
            self.assertIn(True, labels)
            self.assertIn(False, labels)
            self.assertLess(labels.count(True), labels.count(False))
