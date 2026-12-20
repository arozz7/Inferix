"""Entry point of the model tests. Use run.ps1; see docs/testing.md.

Model code is never run straight from a reply. The run commands only save what a model
wrote; `pack verify`, `shooter check` and `grade` run the files you name, after you
have read them.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))  # -I leaves it out

from common import inferix, manifest, pi, settings  # noqa: E402
from common.results import Results  # noqa: E402

SWEEP_SEED = 42
Check = Callable[[str], None]
Prepare = Callable[[inferix.Inferix, Results], tuple[Mapping[str, str], Check]]


def _git(folder: Path, *arguments: str) -> str:
    try:
        run = subprocess.run(["git", "-C", str(folder), *arguments], capture_output=True,
                             text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return "unknown"
    return run.stdout.strip() if run.returncode == 0 else "unknown"


def run_stage(local: settings.Settings, stage: str, name: str, config_name: str,
              models: Sequence[str], seed: int | None, prepare: Prepare,
              running: inferix.Running = inferix.Inferix.running,
              extra: Mapping[str, Any] | None = None) -> Results:
    """Write the manifest, start the test server and run the stage for each model."""
    results = Results(local.results, name)
    server = inferix.Inferix(local.repo, results, config_name)
    server.require(models)
    results.create()
    prompts, check = prepare(server, results)
    about = {"commit": _git(local.repo, "rev-parse", "HEAD"),
             "uncommitted_changes": bool(_git(local.repo, "status", "--porcelain")),
             "pi": pi.version(), **(extra or {})}
    manifest.write(results.folder, manifest.build(
        stage, server.config, config_name, models, seed, prompts, about,
        digest=lambda path: manifest.file_digest(path, local.results / "hash-cache.json")))
    inferix.run_models(server, models, check, running)
    return results


def sweep(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import sweep as stage

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        runner = stage.Sweep(server, results, local.corpus)
        return runner.prompts(), runner.check

    run_stage(local, "sweep", options.results, options.config, options.models, SWEEP_SEED,
              prepare)
    return 0


def pack_run(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import pack as stage

    folder = local.need_pack()

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        local.protected_places()  # fail before a model runs, not after
        runner = stage.PackRun(server, results, folder, local.pi_tools)
        return {name: task["prompt"] for name, task in runner.problems.items()}, runner.check

    run_stage(local, "pack", options.results, options.config, options.models, None, prepare,
              extra={"pack_commit": _git(folder, "rev-parse", "HEAD")})
    return contamination(local, options)


def pack_verify(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import pack as stage

    folder = Results(local.results, options.results).folder
    for key in options.workspaces:
        row = stage.verify(local.need_pack(), folder, key)
        with open(folder / "verified.jsonl", "a", encoding="utf-8") as out:
            out.write(json.dumps(row) + "\n")
        print(json.dumps(row))
    return 0


def contamination(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import contamination as stage

    folder = Results(local.results, options.results).folder
    if not folder.is_dir():
        raise ValueError(f"no results folder: {folder}")
    text, problems = stage.report(folder, local.protected_places())
    text = "\n".join([text, *(f"CHECK: {problem}" for problem in problems)])
    (folder / "contamination.txt").write_text(text + "\n", encoding="utf-8")
    print(text)
    return 1 if problems else 0


def short_prompts(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import prompts as stage

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        return stage.texts(), stage.PromptRun(server, results, options.seed).check

    run_stage(local, "prompts", options.results, options.config, options.models,
              options.seed, prepare)
    return 0


def shooter_run(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import prompts, shooter

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        runner = shooter.ShooterRun(server, results, options.seed)
        return prompts.texts((shooter.NAME,)), runner.check

    run_stage(local, "shooter", options.results, options.config, options.models,
              options.seed, prepare)
    return 0


def shooter_check(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import shooter_check as grader

    for page, result in zip(options.pages, grader.check_files(options.pages)):
        print(page.parent.name, json.dumps(result)[:2000])
    return 0


def blind(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import blind as grader

    out = Results(local.results, options.results).folder
    sources = [Results(local.results, name).folder for name in options.sources]
    local.results.mkdir(parents=True, exist_ok=True)
    print(f"{len(grader.copy(out, sources))} copies in {out}; score them before the key")
    return 0


def grade_debug(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import debug

    print(json.dumps(debug.grade(options.file, options.function), indent=2))
    return 0


def grade_edge(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import edge_cases

    print(json.dumps(edge_cases.grade(options.module, options.tests), indent=2))
    return 0


def grade_refactor(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import refactor

    out = Results(local.results, options.results).folder
    report = refactor.grade(local.repo, options.file, local.results / "refactor-work", out)
    print(json.dumps(report, indent=2))
    return 0


def parser() -> argparse.ArgumentParser:
    main_parser = argparse.ArgumentParser(prog="run.ps1", description="Inferix model tests")
    stages = main_parser.add_subparsers(dest="stage", required=True)

    def command(group: Any, name: str, action: Callable[..., int], help_text: str,
                models: bool = False) -> argparse.ArgumentParser:
        added = group.add_parser(name, help=help_text, description=help_text)
        added.add_argument("--results", required=True, help="name of the results folder")
        if models:
            added.add_argument("--config", default="config.toml",
                               help="config file in the repository")
            added.add_argument("models", nargs="+", help="model names from the config")
        added.set_defaults(action=action)
        return added

    command(stages, "sweep", sweep, "speed, recall, tool calls and Pi file tasks", models=True)
    pack = stages.add_parser("pack", help="coding tasks solved by Pi")
    actions = pack.add_subparsers(dest="pack_action", required=True)
    command(actions, "run", pack_run, "let each model solve the tasks", models=True)
    verify = command(actions, "verify", pack_verify,
                     "run the tests on workspaces whose diffs you have read")
    verify.add_argument("workspaces", nargs="+", help="<model folder>/<problem>")
    command(stages, "contamination", contamination,
            "check that a pack run did not read outside material")
    seeded = [command(stages, "prompts", short_prompts, "the four short prompts",
                      models=True)]
    shooter = stages.add_parser("shooter", help="the single-file game prompt")
    shooter_actions = shooter.add_subparsers(dest="shooter_action", required=True)
    seeded.append(command(shooter_actions, "run", shooter_run, "save each model's game",
                          models=True))
    for added in seeded:
        added.add_argument("--seed", type=int, default=1, help="for a further attempt")
    check = shooter_actions.add_parser(
        "check", help="drive pages you have read in headless Chrome")
    check.add_argument("pages", nargs="+", type=Path, help="index.html files")
    check.set_defaults(action=shooter_check)
    copies = command(stages, "blind", blind, "shuffled copies of replies graded by reading")
    copies.add_argument("sources", nargs="+", help="results folders of prompt runs")
    _grade_commands(stages, command)
    return main_parser


def _grade_commands(stages: Any, command: Callable[..., argparse.ArgumentParser]) -> None:
    grade = stages.add_parser("grade", help="run the checks on code you have read")
    kinds = grade.add_subparsers(dest="grade_kind", required=True)
    debug = kinds.add_parser("debug", help="a fix for the debug prompt")
    debug.add_argument("file", type=Path)
    debug.add_argument("--function", default="base_args", help="name of the reader")
    debug.set_defaults(action=grade_debug)
    edge = kinds.add_parser("edge", help="a fetch_all module")
    edge.add_argument("module", type=Path)
    edge.add_argument("--tests", type=Path, help="the model's own tests (not scored)")
    edge.set_defaults(action=grade_edge)
    rewrite = command(kinds, "refactor", grade_refactor, "a rewritten Rust function")
    rewrite.add_argument("file", type=Path)


def main(arguments: Sequence[str] | None = None) -> int:
    options = parser().parse_args(arguments)
    try:
        return options.action(settings.load(), options)
    except (settings.SettingsError, inferix.ServerError, pi.PiError, ValueError,
            RuntimeError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
