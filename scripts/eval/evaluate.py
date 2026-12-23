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


def jobs_run(local: settings.Settings, options: argparse.Namespace) -> int:
    from common import jobs as job_files
    from stages import jobs as stage

    chosen = job_files.load(stage.FOLDER, options.jobs or None)

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        return stage.case_texts(chosen), stage.JobRun(server, results, chosen, options.runs).check

    run_stage(local, "jobs", options.results, options.config, options.models, None, prepare,
              extra={"runs": options.runs})
    return 0


def jobs_report(local: settings.Settings, options: argparse.Namespace) -> int:
    from common import jobs as job_files
    from stages import jobs as stage

    results = Results(local.results, options.results)
    jobs = job_files.load(stage.FOLDER)
    rows = job_files.regrade(results, jobs) if options.regrade else results.rows()
    text = job_files.report(rows, jobs)
    (results.folder / "report.md").write_text(text, encoding="utf-8")
    print(text)
    return 0


def capabilities_export(local: settings.Settings, options: argparse.Namespace) -> int:
    import datetime
    import tomllib

    from common import capabilities

    notes = tomllib.loads(Path(options.notes).read_text(encoding="utf-8"))
    data = capabilities.build(notes, options.generated or datetime.date.today().isoformat())
    Path(options.out).write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    if options.page:
        Path(options.page).write_text(capabilities.render(data) + "\n", encoding="utf-8")
    print(f"{len(data['capabilities'])} capabilities written to {options.out}")
    return 0


def _capabilities_commands(stages: Any) -> None:
    group = stages.add_parser(
        "capabilities", help="what to use for each capability, for apps and for people")
    actions = group.add_subparsers(dest="capabilities_action", required=True)
    export = actions.add_parser(
        "export", help="write capability-profiles.json (and the page) from the curated notes")
    export.add_argument("--notes", type=Path, default=settings.EVAL_DIR / "capability-notes.toml")
    export.add_argument("--out", type=Path, default=Path("capability-profiles.json"),
                        help="the file to write (keep it next to config.toml)")
    export.add_argument("--page", type=Path, help="also write the readable page here")
    export.add_argument("--generated", help="date to record (default: today)")
    export.set_defaults(action=capabilities_export)


def jobs_export(local: settings.Settings, options: argparse.Namespace) -> int:
    import tomllib

    from common import jobs as job_files
    from common import manifest, profile_export
    from stages import jobs as stage

    notes = tomllib.loads(Path(options.notes).read_text(encoding="utf-8"))
    quality_file = Path(options.quality)
    quality = (tomllib.loads(quality_file.read_text(encoding="utf-8"))
               if quality_file.is_file() else None)
    config = tomllib.loads((local.repo / options.config).read_text(encoding="utf-8"))
    entries = {m["name"]: m for m in config.get("models", [])}
    cache = local.results / "hash-cache.json"
    profiles = profile_export.build(
        local.results, notes, entries, job_files.load(stage.FOLDER),
        lambda path: manifest.file_digest(path, cache), options.allow_stale, quality=quality)
    Path(options.out).write_text(json.dumps(profiles, indent=2) + "\n", encoding="utf-8")
    print(f"{len(profiles['models'])} models written to {options.out}")
    return 0


def jobs_blind(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import blind as grader

    out = Results(local.results, options.results).folder
    sources = [Results(local.results, name).folder for name in options.sources]
    local.results.mkdir(parents=True, exist_ok=True)
    key = grader.copy_cases(out, sources, options.jobs)
    print(f"{len(key)} copies in {out}; score them before the key")
    return 0


def pages_run(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import pages as stage

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        runner = stage.PagesRun(server, results, options.pages, options.seed)
        return runner.pages, runner.check

    run_stage(local, "pages", options.results, options.config, options.models,
              options.seed, prepare)
    return 0


def images_run(local: settings.Settings, options: argparse.Namespace) -> int:
    from stages import images as stage

    def prepare(server: inferix.Inferix, results: Results) -> tuple[Mapping[str, str], Check]:
        runner = stage.ImagesRun(server, results, options.prompts, options.seed, options.size,
                                 options.lora)
        return runner.prompts, runner.check

    run_stage(local, "images", options.results, options.config, options.models,
              options.seed, prepare)
    return 0


def images_blind(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import blind as grader
    from stages import images as stage

    out = Results(local.results, options.results).folder
    sources = [Results(local.results, name).folder for name in options.sources]
    local.results.mkdir(parents=True, exist_ok=True)
    key = grader.copy_images(out, sources, options.prompt or stage.names())
    print(f"{len(key)} picture copies in {out}; rank them before the key")
    return 0


def pages_check(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import page_check as grader

    for page, result in zip(options.pages, grader.check_files(options.pages)):
        for view, found in result.items():
            print(page.parent.parent.name, page.parent.name, view,
                  json.dumps({k: found.get(k) for k in (
                      "colours", "moved", "canvases", "text_chars", "overflow_x",
                      "error_count", "blocked", "check_failed")}))
    return 0


def pages_blind(local: settings.Settings, options: argparse.Namespace) -> int:
    from graders import blind as grader
    from stages import pages as stage

    out = Results(local.results, options.results).folder
    sources = [Results(local.results, name).folder for name in options.sources]
    local.results.mkdir(parents=True, exist_ok=True)
    key = grader.copy_pages(out, sources, options.page or stage.names())
    print(f"{len(key)} page copies in {out}; score them before the key")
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
    _jobs_commands(stages, command)
    _pages_commands(stages, command)
    _images_commands(stages, command)
    _capabilities_commands(stages)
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


def _jobs_commands(stages: Any, command: Callable[..., argparse.ArgumentParser]) -> None:
    jobs = stages.add_parser("jobs", help="format, reasoning, extraction, story and other jobs")
    actions = jobs.add_subparsers(dest="jobs_action", required=True)
    run = command(actions, "run", jobs_run, "ask each job's cases several times", models=True)
    run.add_argument("--jobs", nargs="*", help="only these jobs (default: all)")
    run.add_argument("--runs", type=int, default=3, help="attempts per case")
    report = command(actions, "report", jobs_report, "pass rates, balance and roles of a run")
    report.add_argument("--regrade", action="store_true",
                        help="score the saved replies again with the current job files")
    export = actions.add_parser(
        "export", help="write model-profiles.json from results, for Inferix to serve")
    export.add_argument("--notes", type=Path, default=settings.EVAL_DIR / "model-notes.local.toml",
                        help="which results belong to which model (see model-notes.example.toml)")
    export.add_argument("--quality", type=Path, default=settings.EVAL_DIR / "quality-notes.toml",
                        help="the curated order of models per task (see quality-notes.toml)")
    export.add_argument("--config", default="config.toml", help="config file in the repository")
    export.add_argument("--out", type=Path, default=Path("model-profiles.json"),
                        help="the file to write (keep it next to config.toml)")
    export.add_argument("--allow-stale", action="store_true",
                        help="export even when results were measured on another copy of a file")
    export.set_defaults(action=jobs_export)
    blind_jobs = command(actions, "blind", jobs_blind,
                         "shuffled copies of replies that are graded by reading")
    blind_jobs.add_argument("sources", nargs="+", help="results folders of job runs")
    blind_jobs.add_argument("--jobs", nargs="+", default=["planning", "narrative"])


def _pages_commands(stages: Any, command: Callable[..., argparse.ArgumentParser]) -> None:
    pages = stages.add_parser("pages", help="single-file 3D, game and website prompts")
    actions = pages.add_subparsers(dest="pages_action", required=True)
    run = command(actions, "run", pages_run, "save each model's pages", models=True)
    run.add_argument("--pages", nargs="*", help="only these pages (default: all)")
    run.add_argument("--seed", type=int, default=1, help="for a further attempt")
    check = actions.add_parser("check", help="open pages you have read in headless Chrome")
    check.add_argument("pages", nargs="+", type=Path, help="index.html files")
    check.set_defaults(action=pages_check)
    blind = command(actions, "blind", pages_blind, "shuffled copies of pages and screenshots")
    blind.add_argument("sources", nargs="+", help="results folders of page runs")
    blind.add_argument("--page", nargs="*", help="only these pages")


def _images_commands(stages: Any, command: Callable[..., argparse.ArgumentParser]) -> None:
    from stages import images

    group = stages.add_parser("images", help="pictures from the image models")
    actions = group.add_subparsers(dest="images_action", required=True)
    run = command(actions, "run", images_run, "save each image model's pictures", models=True)
    run.add_argument("--prompts", nargs="*", help="only these prompts (default: all)")
    run.add_argument("--seed", type=int, default=images.SEED)
    run.add_argument("--size", default=images.SIZE, help="width x height, e.g. 1024x1024")
    run.add_argument("--lora", help="name of a configured LoRA style to apply to every picture")
    blind = command(actions, "blind", images_blind, "shuffled copies of pictures")
    blind.add_argument("sources", nargs="+", help="results folders of image runs")
    blind.add_argument("--prompt", nargs="*", help="only these prompts")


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
