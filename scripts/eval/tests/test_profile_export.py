"""Exporting profiles: speed and job results are read, roles are strict, stale results
are refused, and nothing private gets out."""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from common import jobs, profile_export, profiles
from common.results import Results
from tests.support import TempTest

MODEL = "Big-Q4"


def case(job: str, batch: str, passed: bool, run: int = 1, label: bool | None = None) -> dict[str, Any]:
    return {"step": "case", "model": MODEL, "job": job, "case": f"{job}-{batch}{run}",
            "batch": batch, "run": run, "passed": passed, "cut_off": False, "label": label,
            "gen_n": 100, "wall_s": 4.0}


class ProfileExportTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.models = self.top / "models"
        self.models.mkdir()
        self.gguf = self.models / "big.gguf"
        self.gguf.write_bytes(b"weights")
        self.entries = {MODEL: {"name": MODEL, "path": str(self.gguf)}}
        self.job_defs = [jobs.Job("format", "fast sub-agent", ""),
                         jobs.Job("narrative", "story writer", ""),
                         jobs.Job("review", "code reviewer", "")]
        self.root = self.top / "results"
        self.root.mkdir()

    def sweep(self, sha: str | None = None) -> None:
        results = Results(self.root, "sweep-1")
        results.create()
        for step, fields in (
                ("load", {"wall_s": 40.0}), ("memory-after-load", {"gpu_gib": [14.1, 5.0]}),
                ("short-summary", {"decode_median": 31.1}),
                ("half", {"depth": 98304, "prefill_tps": 1241.0, "decode_tps": 24.3, "found": 3}),
                ("full", {"depth": 188608, "prefill_tps": 1098.0, "decode_tps": 19.4, "found": 3}),
                ("tool-script", {"exit": 0}), ("pi-tasks", {"correct": [True, True]})):
            results.record(MODEL, step, **fields)
        manifest = {"created": "2026-12-18 22:51:20", "models": {MODEL: {
            "file": "big.gguf", "size_bytes": 7, "llama_server": "version: 1 (build 13489)",
            "entry": {"context_size": 196608, "devices": ["Vulkan1"], "ubatch_size": 512,
                      "load": {"temperature": 1.0}}, **({"sha256": {"big.gguf": sha}} if sha else {})}}}
        (results.folder / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

    def job_run(self, rows: list[dict[str, Any]]) -> None:
        results = Results(self.root, "jobs-1")
        results.create()
        with open(results.file, "w", encoding="utf-8") as out:
            out.writelines(json.dumps(r) + "\n" for r in rows)

    def export(self, notes: dict[str, Any] | None = None, allow_stale: bool = False,
               digest: Any = lambda path: "ab" * 32) -> dict[str, Any]:
        notes = notes or {"models": {MODEL: {"sweep": "sweep-1", "jobs": "jobs-1",
                                             "backend": "Vulkan, one card"}}}
        return profile_export.build(self.root, notes, self.entries, self.job_defs, digest,
                                    allow_stale, today="2026-12-19")

    def good_jobs(self) -> list[dict[str, Any]]:
        return [case(j, b, True, r) for j in ("format", "narrative") for b in "AB" for r in (1, 2)]

    def test_speed_jobs_roles_and_files_are_collected(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs() + [case("review", "A", True), case("review", "B", False)])
        (model,) = self.export()["models"]
        self.assertEqual(model["speed"]["reply_tps_short"], 31.1)
        self.assertEqual(model["speed"]["depths"][1], {
            "tokens": 188608, "read_tps": 1098.0, "reply_tps": 19.4, "recall": "3/3"})
        self.assertTrue(model["speed"]["tools_ok"] and model["speed"]["pi_ok"])
        self.assertEqual(model["jobs"]["format"]["verdict"], "good")
        self.assertEqual(model["jobs"]["review"]["verdict"], "unsettled")
        self.assertEqual(model["roles"]["fit"], ["fast sub-agent", "story writer"])
        self.assertEqual(model["roles"]["not_fit"], ["code reviewer"])
        self.assertEqual(model["files"], [{"name": "big.gguf", "size_bytes": 7, "sha256": "ab" * 32}])
        self.assertEqual(model["measured"]["date"], "2026-12-18")
        self.assertEqual(model["settings"]["devices"], ["Vulkan1"])

    def test_jobs_from_several_folders_are_combined(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs())
        second = Results(self.root, "jobs-2")
        second.create()
        with open(second.file, "w", encoding="utf-8") as out:
            out.writelines(json.dumps(case("review", b, True, r)) + "\n"
                           for b in "AB" for r in (1, 2))
        notes = {"models": {MODEL: {"sweep": "sweep-1", "jobs": ["jobs-1", "jobs-2"]}}}
        (model,) = self.export(notes)["models"]
        self.assertEqual(model["jobs"]["format"]["verdict"], "good")
        self.assertEqual(model["jobs"]["review"]["verdict"], "good")

    def test_old_pass_flags_are_replaced_by_scoring_the_saved_replies_again(self) -> None:
        self.sweep()
        checks = ({"type": "contains", "all": ["ok"]},)
        make = lambda batch: jobs.Case("c-" + batch, batch, (), ("hi",), checks)  # noqa: E731
        self.job_defs = [jobs.Job("format", "fast sub-agent", "", (make("A"), make("B")))]
        rows = [case("format", b, False) | {"case": f"c-{b}"} for b in "AB"]
        self.job_run(rows)
        for b in "AB":
            reply = self.root / "jobs-1" / MODEL / "format" / f"c-{b}.1.reply.md"
            reply.parent.mkdir(parents=True, exist_ok=True)
            reply.write_text("all ok", encoding="utf-8")
        (model,) = self.export()["models"]
        self.assertEqual(model["jobs"]["format"]["verdict"], "good")
        self.assertEqual(model["roles"]["fit"], ["fast sub-agent"])

    def test_story_writer_is_rules_only_until_a_blind_grade_is_recorded(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs())
        (model,) = self.export()["models"]
        self.assertEqual(model["roles"]["rules_only"], ["story writer"])
        graded = {"models": {MODEL: {"sweep": "sweep-1", "jobs": "jobs-1",
                                     "blind_graded": ["story writer"]}}}
        (model,) = self.export(graded)["models"]
        self.assertEqual(model["roles"]["rules_only"], [])

    def test_a_withheld_role_moves_to_not_fit_with_its_reason_shown(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs())
        notes = {"models": {MODEL: {"sweep": "sweep-1", "jobs": "jobs-1",
                                    "withhold_roles": {"story writer": "weak in the long form"}}}}
        (model,) = self.export(notes)["models"]
        self.assertEqual(model["roles"]["fit"], ["fast sub-agent"])
        self.assertIn("story writer", model["roles"]["not_fit"])
        self.assertEqual(model["roles"]["rules_only"], [])
        self.assertEqual(model["caveats"], ["Not recommended as story writer: weak in the long form"])

    def test_a_role_with_a_job_never_run_is_untested_not_fit(self) -> None:
        self.sweep()
        self.job_run([case("format", b, True) for b in "AB"])
        (model,) = self.export()["models"]
        self.assertEqual(model["roles"]["fit"], ["fast sub-agent"])
        self.assertEqual(model["roles"]["untested"], ["code reviewer", "story writer"])

    def test_model_with_no_results_is_untested(self) -> None:
        (model,) = self.export({"models": {MODEL: {}}})["models"]
        self.assertEqual(model["status"], "untested")
        self.assertEqual(model["roles"]["fit"], [])

    def test_results_from_another_copy_of_the_file_are_refused(self) -> None:
        self.sweep(sha="cd" * 32)
        self.job_run(self.good_jobs())
        with self.assertRaises(profile_export.StaleResults):
            self.export()
        (model,) = self.export(allow_stale=True)["models"]
        self.assertIn("older copy", model["caveats"][0])

    def test_checksum_from_the_notes_covers_results_without_one(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs())
        notes = {"models": {MODEL: {"sweep": "sweep-1", "jobs": "jobs-1",
                                    "sha256": {"big.gguf": "ef" * 32}}}}
        with self.assertRaises(profile_export.StaleResults):
            self.export(notes)

    def test_split_models_list_every_part_and_the_projector(self) -> None:
        for name in ("m-00001-of-00002.gguf", "m-00002-of-00002.gguf", "proj.gguf"):
            (self.models / name).write_bytes(b"x")
        entry = {"path": str(self.models / "m-00001-of-00002.gguf"), "mmproj_path": "proj.gguf"}
        names = [f["name"] for f in profile_export.describe_files(entry, lambda p: "00")]
        self.assertEqual(names, ["m-00001-of-00002.gguf", "m-00002-of-00002.gguf", "proj.gguf"])

    def test_nothing_private_gets_into_the_file(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs())
        text = json.dumps(self.export())
        self.assertNotIn(str(self.top).replace("\\", "/"), text.replace("\\\\", "/"))
        profiles.validate(json.loads(text))
        notes = {"models": {MODEL: {"sweep": "sweep-1", "caveats": [r"see C:\Users\me\x"]}}}
        with self.assertRaises(profiles.ProfileError):
            self.export(notes)

    def test_unknown_model_in_the_notes_is_an_error(self) -> None:
        with self.assertRaises(profiles.ProfileError):
            self.export({"models": {"Other": {}}})

    # -- curated quality order and inherited profiles ----------------------------------

    def quality_export(self, order: dict[str, Any], extra_models: dict[str, Any] | None = None,
                       prepared: bool = False):
        if not prepared:
            self.sweep()
            self.job_run(self.good_jobs())
        notes = {"models": {MODEL: {"sweep": "sweep-1", "jobs": "jobs-1"}, **(extra_models or {})}}
        return profile_export.build(self.root, notes, self.entries, self.job_defs,
                                    lambda path: "ab" * 32, False, today="2026-12-19",
                                    quality={"order": order})

    def test_the_curated_order_is_written_with_its_basis_and_caveats(self) -> None:
        order = {"coding agent": [{"model": MODEL, "basis": "first on page tests",
                                   "caveats": ["slow reads"]}],
                 "default": [{"model": MODEL, "basis": "only model"}]}
        written = self.quality_export(order)["quality_order"]
        self.assertEqual(written["coding agent"][0],
                         {"model": MODEL, "basis": "first on page tests", "caveats": ["slow reads"]})
        self.assertEqual(written["default"][0]["caveats"], [])

    def test_a_file_without_quality_notes_has_no_order(self) -> None:
        self.sweep()
        self.job_run(self.good_jobs())
        self.assertNotIn("quality_order", self.export())

    def test_a_bad_curated_order_is_refused(self) -> None:
        bad = {
            "unknown model": {"default": [{"model": "Nope", "basis": "x"}]},
            "missing basis": {"default": [{"model": MODEL, "basis": " "}]},
            "unknown role": {"dance": [{"model": MODEL, "basis": "x"}]},
            "listed twice": {"default": [{"model": MODEL, "basis": "x"}, {"model": MODEL, "basis": "y"}]},
        }
        self.sweep()
        self.job_run(self.good_jobs())
        for label, order in bad.items():
            with self.subTest(label), self.assertRaises(profiles.ProfileError):
                self.quality_export(order, prepared=True)

    def test_a_variant_inherits_the_results_of_the_model_it_is_the_same_as(self) -> None:
        other = self.models / "big-q8.gguf"
        other.write_bytes(b"heavier weights")
        self.entries["Big-Q8"] = {"name": "Big-Q8", "path": str(other), "context_size": 196608,
                                  "load": {"spec_type": "draft-dflash",
                                           "draft_model": "D:/models/dflash.gguf"}}
        variant = {"profile_from": MODEL, "backend": "Vulkan, both cards",
                   "speed": {"reply_tps_short": 36.0, "load_s": 70.0},
                   "caveats": ["Quality inferred from the leaderboard"]}
        result = self.quality_export({}, {"Big-Q8": variant})
        base, copy = result["models"]
        self.assertEqual(copy["name"], "Big-Q8")
        self.assertEqual(copy["status"], "current")
        self.assertEqual(copy["roles"], base["roles"])
        self.assertEqual(copy["jobs"], base["jobs"])
        self.assertEqual(copy["files"], [{"name": "big-q8.gguf", "size_bytes": 15, "sha256": "ab" * 32}])
        self.assertEqual(copy["speed"], {"depths": [], "reply_tps_short": 36.0, "load_s": 70.0})
        self.assertEqual(copy["settings"]["load"],
                         {"spec_type": "draft-dflash", "draft_model": "dflash.gguf"})
        self.assertEqual(copy["settings"]["context_size"], 196608)
        self.assertIn("Quality inferred from the leaderboard", copy["caveats"])
        self.assertTrue(any("inherited from Big-Q4" in c for c in copy["caveats"]), copy["caveats"])

    def test_a_variant_of_an_unknown_model_is_an_error(self) -> None:
        self.entries["Big-Q8"] = {"name": "Big-Q8", "path": str(self.gguf)}
        with self.assertRaises(profiles.ProfileError):
            self.quality_export({}, {"Big-Q8": {"profile_from": "Missing"}})

