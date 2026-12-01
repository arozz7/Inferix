"""Local paths for the model tests, read from `settings.local.toml`."""
from __future__ import annotations

import tomllib
from dataclasses import dataclass
from pathlib import Path

EVAL_DIR = Path(__file__).resolve().parent.parent
REPO = EVAL_DIR.parent.parent
DEFAULT_FILE = EVAL_DIR / "settings.local.toml"
KNOWN = ("results", "protected", "pack", "pi_tools", "corpus")
DEFAULTS = {"pi_tools": "~/.pi/agent/bin", "corpus": "~/.cargo/registry/src"}


class SettingsError(Exception):
    """A setting is missing or points somewhere it must not."""


@dataclass(frozen=True)
class Settings:
    repo: Path
    results: Path
    protected: tuple[Path, ...]
    pack: Path | None
    pi_tools: Path
    corpus: Path

    def need_pack(self) -> Path:
        if self.pack is None:
            raise SettingsError("set `pack` to the agent-problem-pack folder of a clone")
        return self.pack

    def protected_places(self) -> tuple[Path, ...]:
        """What a model must not read during a coding task. All must exist."""
        configs = sorted(p for p in self.repo.glob("config*.toml")
                         if p.name != "config.example.toml")
        places = (self.results, *self.protected, self.need_pack().parent,
                  self.repo / "scripts" / "eval", *configs)
        for place in places:
            if not place.exists():
                raise SettingsError(f"protected place does not exist (results?): {place}")
        return places


def _path(name: str, value: object) -> Path:
    if not isinstance(value, str):
        raise SettingsError(f"`{name}` must be a path written as text")
    path = Path(value).expanduser()
    if not path.is_absolute():
        raise SettingsError(f"`{name}` must be an absolute path: {value}")
    return path.resolve()


def _existing(name: str, value: object) -> Path:
    path = _path(name, value)
    if not path.exists():
        raise SettingsError(f"`{name}` points to a folder that does not exist: {path}")
    return path


def load(file: Path = DEFAULT_FILE, repo: Path = REPO) -> Settings:
    """Read and check the settings. Nothing is created."""
    if not file.exists():
        raise SettingsError(f"{file} not found: copy settings.example.toml to it and edit it")
    values = tomllib.loads(file.read_text(encoding="utf-8")).get("paths", {})
    unknown = sorted(set(values) - set(KNOWN))
    if unknown:
        raise SettingsError(f"unknown setting: {', '.join(unknown)}")
    for name in ("results", "protected"):
        if name not in values:
            raise SettingsError(f"`{name}` is missing from [paths] in {file}")
    repo = repo.resolve()
    results = _path("results", values["results"])
    if results.is_relative_to(repo) or repo.is_relative_to(results):
        raise SettingsError(f"`results` must be outside the repository and not contain it: {results}")
    if not isinstance(values["protected"], list):
        raise SettingsError("`protected` must be a list (it may be empty)")
    values = {**DEFAULTS, **values}
    return Settings(
        repo=repo,
        results=results,
        protected=tuple(_existing("protected", v) for v in values["protected"]),
        pack=_existing("pack", values["pack"]) if "pack" in values else None,
        pi_tools=_path("pi_tools", values["pi_tools"]),
        corpus=_path("corpus", values["corpus"]),
    )
