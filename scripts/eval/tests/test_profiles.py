"""The profile schema accepts a good file and refuses a bad or leaking one."""
from __future__ import annotations

import copy
import unittest
from typing import Any

from common import profiles


def model(**changes: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "name": "m", "status": "current",
        "files": [{"name": "m.gguf", "size_bytes": 10, "sha256": "ab" * 32}],
        "measured": {"date": "2026-12-19", "llama_cpp": "build 13489"},
        "speed": {}, "settings": {}, "caveats": [],
        "jobs": {"format": {"A": "5/6", "B": "5/6", "verdict": "good"}},
        "roles": {"fit": ["story writer"], "not_fit": [], "untested": [], "rules_only": ["story writer"]},
    }
    base.update(changes)
    return base


def file(*models: dict[str, Any]) -> dict[str, Any]:
    return {"schema": 1, "generated": "2026-12-19", "tasks": dict(profiles.DEFAULT_TASKS),
            "job_roles": {"format": "fast sub-agent"}, "models": list(models)}


class ProfilesTest(unittest.TestCase):
    def test_good_file_is_accepted(self) -> None:
        profiles.validate(file(model()))

    def test_bad_shapes_are_refused(self) -> None:
        bad = [
            file(model(status="stale")),
            file(model(files=[{"name": "m.gguf", "size_bytes": 10}])),
            file(model(files=[{"name": "m.gguf", "size_bytes": 0, "sha256": "x"}])),
            file(model(jobs={"format": {"A": "1/1", "B": "1/1", "verdict": "great"}})),
            file(model(jobs={"format": {"A": "1/1", "verdict": "good"}})),
            file(model(roles={"fit": [], "not_fit": [], "untested": [], "rules_only": ["x"]})),
            file(model(roles={"fit": ["a"], "not_fit": ["a"], "untested": [], "rules_only": []})),
            file(model(), model()),
            {**file(model()), "schema": 2},
            {**file(model()), "tasks": {}},
            {**file(model()), "job_roles": {}},
            file(model(jobs={"unknown": {"A": "1/1", "B": "1/1", "verdict": "good"}})),
        ]
        for case in bad:
            with self.assertRaises(profiles.ProfileError, msg=str(case)[:80]):
                profiles.validate(case)

    def test_private_looking_text_is_refused(self) -> None:
        for leak in (r"C:\Users\someone\m.gguf", "O:/llama/Models/x.gguf", "/home/me/x",
                     "api_key = abc", "token hf_abcdefghijklmnop"):
            with self.assertRaises(profiles.ProfileError, msg=leak):
                profiles.validate(file(model(caveats=[leak])))

    def test_missing_keys_name_the_model(self) -> None:
        broken = copy.deepcopy(model())
        del broken["roles"]
        with self.assertRaisesRegex(profiles.ProfileError, "m: missing roles"):
            profiles.validate(file(broken))


class ExampleFileTest(unittest.TestCase):
    def test_the_example_in_docs_is_valid_and_made_up(self) -> None:
        import json
        from pathlib import Path
        text = (Path(__file__).resolve().parents[3] / "docs" / "model-profiles.example.json"
                ).read_text(encoding="utf-8")
        profiles.validate(json.loads(text))
        self.assertIn("Example data, not a real model", text)

    def test_the_examples_roles_follow_the_exporters_rules(self) -> None:
        import json
        from pathlib import Path

        from common import profile_export
        text = (Path(__file__).resolve().parents[3] / "docs" / "model-profiles.example.json"
                ).read_text(encoding="utf-8")
        example = json.loads(text)
        for model in example["models"]:
            again = profile_export.roles(model["jobs"], example["job_roles"])
            self.assertEqual({k: sorted(v) for k, v in model["roles"].items()},
                             {k: sorted(v) for k, v in again.items()}, model["name"])
