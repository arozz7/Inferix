"""Make a GGUF quantization from a model's original safetensors.

python quantize.py ORG/NAME --type Q6_K           (or a folder instead of ORG/NAME)

Steps: find or download the weights, convert them with llama.cpp's converter, quantize
with the publisher's imatrix, checksum, back up, and print a [[models]] entry. See
docs/quantizing.md.
"""
import argparse
import json
import os
import subprocess
import sys
import tomllib
from pathlib import Path

import imatrix
import originals
import steps

HERE = Path(__file__).resolve().parent


def run(command: list[str], log: Path, env: dict, cwd: Path) -> str:
    """Run a program, keeping its output in `log`."""
    print(f"running {Path(command[0]).name} (log: {log})", flush=True)
    with log.open("w", encoding="utf-8") as out:
        code = subprocess.run(command, stdout=out, stderr=subprocess.STDOUT, env=env, cwd=cwd).returncode
    text = log.read_text(encoding="utf-8", errors="replace")
    if code != 0:
        raise steps.Stop(f"{Path(command[0]).name} failed ({code}):\n{text[-1500:]}")
    return text


def settings() -> dict:
    path = HERE / "settings.local.toml"
    if not path.exists():
        raise steps.Stop("copy settings.example.toml to settings.local.toml and set the paths")
    return {k: Path(v).expanduser() for k, v in tomllib.loads(path.read_text(encoding="utf-8"))["paths"].items()}


def convert(paths: dict, source: Path, out: Path, env: dict, mmproj: bool) -> None:
    """Convert into `out`, unless an earlier run already did."""
    if out.exists():
        print(f"using the earlier conversion {out}")
        return
    part = out.with_name(out.stem + ".part.gguf")
    command = steps.convert_command(str(paths["python"]), paths["converter"], source, part, mmproj)
    run(command, out.with_suffix(".log"), env, out.parent)
    # For a projector the converter may put "mmproj-" before the name it was given.
    prefixed = part.with_name(f"mmproj-{part.name}")
    steps.publish(prefixed if mmproj and prefixed.exists() else part, out)


def make(
    args: argparse.Namespace, paths: dict, source: Path, full: Path, final: Path, env: dict
) -> None:
    """Convert and quantize `source` into `final`."""
    work, output = full.parent, final.parent
    matrix = None
    if args.imatrix:
        matrix = args.imatrix.resolve(strict=True)
    elif not args.no_imatrix:
        if Path(args.source).is_dir():
            raise steps.Stop("for a folder, give --imatrix FILE or --no-imatrix")
        matrix = imatrix.find(args.source, paths["work"] / "imatrix")

    weights = sum(p.stat().st_size for p in source.rglob("*.safetensors"))
    if not full.exists():
        steps.need_space(work, weights * 11 // 10)
    convert(paths, source, full, env, mmproj=False)

    part = output / f"{final.stem}.part.gguf"
    command = steps.quantize_command(paths["llama"], full, part, args.type, matrix)
    estimate = run([command[0], "--dry-run", *command[1:]], work / "dry-run.log", env, work)
    steps.need_space(output, steps.quant_bytes(estimate))
    log = run(command, work / f"quantize-{args.type}.log", env, work)
    if matrix:
        entries, missing = steps.imatrix_report(log)
        print(f"imatrix used: {entries} entries, {missing} tensors without data")
    steps.publish(part, final)


def quantize(args: argparse.Namespace) -> None:
    paths = settings()
    server = [str(paths["llama"] / "llama-server"), "--version"]
    version = subprocess.run(server, capture_output=True, text=True)
    steps.check_version(paths["converter"], version.stdout + version.stderr)

    source = originals.find(args.source, paths["originals"])
    steps.check_model_code(source, args.allow_model_code)
    name = args.name or source.name
    work, output = paths["work"] / name, paths["output"] / name
    final = output / f"{name}-{args.type}.gguf"
    full = work / f"{name}-full.gguf"
    existing = [p for p in [*work.glob("*.gguf"), *output.glob("*.gguf")] if ".part" not in p.name]
    steps.claim(work, originals.identity(source), existing)
    for folder in (output, paths["temp"]):
        folder.mkdir(parents=True, exist_ok=True)
    env = steps.converter_env(dict(os.environ), paths["temp"])

    if final.exists():
        print(f"using the existing {final}; not quantizing again")
    else:
        make(args, paths, source, full, final, env)
    made = [final]

    config = json.loads((source / "config.json").read_text(encoding="utf-8"))
    if "vision_config" in config and not args.no_mmproj:
        projector = output / f"mmproj-{name}.gguf"
        convert(paths, source, projector, env, mmproj=True)
        made.append(projector)

    for path in made:
        sha = steps.backup(path, paths["backup"] / name)
        path.with_name(path.name + ".sha256").write_text(f"{sha} *{path.name}\n", encoding="ascii")
        print(f"{path}  {path.stat().st_size / 1e9:.2f} GB  sha256 {sha[:16]}...  backed up")

    if full.exists():
        print(f"\nThe 16-bit file is kept: {full} ({full.stat().st_size / 1e9:.1f} GB)")
    print("\nFor config.toml:\n")
    print(f'[[models]]\nname = "{name}-{args.type}"\npath = "{final.as_posix()}"')
    if len(made) > 1:
        print(f'mmproj_path = "{made[1].as_posix()}"')


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("source", help="Hugging Face repo (org/name) or a folder with safetensors")
    parser.add_argument("--type", required=True, help="a llama-quantize type, e.g. Q6_K, Q8_0, Q4_K_M")
    parser.add_argument("--name", help="name of the output files (default: the model's)")
    choice = parser.add_mutually_exclusive_group()
    choice.add_argument("--imatrix", type=Path, help="use this imatrix file")
    choice.add_argument("--no-imatrix", action="store_true")
    parser.add_argument("--no-mmproj", action="store_true", help="skip the vision projector")
    parser.add_argument("--allow-model-code", action="store_true")
    try:
        quantize(parser.parse_args())
    except steps.Stop as stop:
        print(f"stopped: {stop}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
