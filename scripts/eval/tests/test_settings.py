"""Settings must name every location, and results must stay outside the repository."""
from __future__ import annotations

from pathlib import Path

from common import settings
from tests.support import TempTest


class SettingsTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.repo = self.top / "repo"
        (self.repo / "scripts" / "eval").mkdir(parents=True)
        for name in ("config.toml", "config.local.toml", "config.example.toml"):
            self.write(f"repo/{name}", "")
        (self.top / "older").mkdir()
        (self.top / "clone" / "pack").mkdir(parents=True)

    def load(self, **changed: str | None) -> settings.Settings:
        values: dict[str, str | None] = {
            "results": f'"{(self.top / "results").as_posix()}"',
            "protected": f'["{(self.top / "older").as_posix()}"]',
            "pack": f'"{(self.top / "clone" / "pack").as_posix()}"',
        }
        values.update(changed)
        text = "[paths]\n" + "".join(f"{k} = {v}\n" for k, v in values.items() if v)
        return settings.load(self.write("settings.local.toml", text), self.repo)

    def test_missing_setting_is_named(self) -> None:
        for name in ("results", "protected"):
            with self.assertRaisesRegex(settings.SettingsError, name):
                self.load(**{name: None})

    def test_missing_file_says_what_to_copy(self) -> None:
        with self.assertRaisesRegex(settings.SettingsError, "settings.example.toml"):
            settings.load(self.top / "absent.toml", self.repo)

    def test_results_inside_repository_is_refused(self) -> None:
        for place in (self.repo, self.repo / "eval-results", self.top):
            with self.assertRaisesRegex(settings.SettingsError, "repository"):
                self.load(results=f'"{place.as_posix()}"')

    def test_relative_path_is_refused(self) -> None:
        with self.assertRaisesRegex(settings.SettingsError, "absolute"):
            self.load(results='"results"')

    def test_missing_protected_folder_is_refused(self) -> None:
        absent = (self.top / "gone").as_posix()
        with self.assertRaisesRegex(settings.SettingsError, "gone"):
            self.load(protected=f'["{absent}"]')

    def test_unknown_setting_is_refused(self) -> None:
        with self.assertRaisesRegex(settings.SettingsError, "protcted"):
            self.load(protcted="[]")

    def test_protected_places(self) -> None:
        loaded = self.load()
        (self.top / "results").mkdir()
        places = set(loaded.protected_places())
        self.assertEqual(places, {
            self.top / "results", self.top / "older", self.top / "clone",
            self.repo / "scripts" / "eval", self.repo / "config.toml",
            self.repo / "config.local.toml"})

    def test_protected_places_need_the_results_folder(self) -> None:
        with self.assertRaisesRegex(settings.SettingsError, "results"):
            self.load().protected_places()

    def test_pack_is_only_needed_for_the_pack(self) -> None:
        loaded = self.load(pack=None)
        self.assertIsNone(loaded.pack)
        with self.assertRaisesRegex(settings.SettingsError, "pack"):
            loaded.need_pack()

    def test_example_file_lists_every_setting(self) -> None:
        text = (Path(__file__).parent.parent / "settings.example.toml").read_text("utf-8")
        for name in settings.KNOWN:
            self.assertIn(name, text)
