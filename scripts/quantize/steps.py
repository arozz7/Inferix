"""The steps of a quantization and the checks around them."""
import hashlib
import json
import re
import shutil
from pathlib import Path


class Stop(Exception):
    """A reason to stop, worded for the person running the tool."""


def digest(path: Path) -> str:
    sha = hashlib.sha256()
    with path.open("rb") as handle:
        while block := handle.read(8 << 20):
            sha.update(block)
    return sha.hexdigest()


def check_version(converter: Path, server_version: str) -> None:
    """The converter source and the llama.cpp build must be the same release."""
    tag = re.search(r"b(\d+)$", converter.name)
    build = re.search(r"build (\d+)", server_version)
    if not tag or not build or tag.group(1) != build.group(1):
        found = build.group(1) if build else "unknown"
        raise Stop(f"the converter is {converter.name} but llama.cpp is build {found}")


def claim(work: Path, source: dict, made: list[Path]) -> None:
    """Record what `work` and its outputs are made from, so that a later run reuses
    them only for the same weights. `made` lists the files already there."""
    record = work / "source.json"
    if record.exists():
        if json.loads(record.read_text(encoding="utf-8")) == source:
            return
        raise Stop(f"{work} was made from other weights; pick another --name")
    if made:
        raise Stop(f"{made[0]} exists and nothing says what it was made from; pick another --name")
    work.mkdir(parents=True, exist_ok=True)
    record.write_text(json.dumps(source), encoding="utf-8")


def check_model_code(folder: Path, allow: bool) -> None:
    """The converter lets a model folder run its own Python code while it reads the tokenizer."""
    code = sorted(p.name for p in folder.rglob("*.py"))
    if code and not allow:
        raise Stop(
            f"{folder} has its own code ({', '.join(code)}), which the converter may run. "
            "Read it, then pass --allow-model-code."
        )


def convert_command(
    python: str, converter: Path, folder: Path, out: Path, mmproj: bool = False
) -> list[str]:
    # Not -I: the converter imports the modules beside it.
    command = [python, "-s", "-E", "-B", "-X", "utf8", str(converter / "convert_hf_to_gguf.py")]
    command += [str(folder), "--outfile", str(out), "--outtype", "auto"]
    return command + (["--mmproj"] if mmproj else [])


def converter_env(env: dict, temp: Path) -> dict:
    clean = {k: v for k, v in env.items() if k != "NO_LOCAL_GGUF"}
    return {**clean, "HF_HUB_OFFLINE": "1", "TEMP": str(temp), "TMP": str(temp)}


def quantize_command(
    llama: Path, full: Path, out: Path, kind: str, imatrix: Path | None
) -> list[str]:
    command = [str(llama / "llama-quantize")]
    if imatrix:
        command += ["--imatrix", str(imatrix)]
    return command + [str(full), str(out), kind]


def quant_bytes(log: str) -> int:
    found = re.search(r"quant size\s*=\s*([\d.]+) MiB", log)
    if not found:
        raise Stop("llama-quantize gave no size estimate")
    return int(float(found.group(1)) * 1024 * 1024)


def imatrix_report(log: str) -> tuple[int, int]:
    """(entries loaded, tensors quantized without data). Stops if none were loaded."""
    loaded = re.search(r"loaded (\d+) importance matrix entries", log)
    if not loaded or int(loaded.group(1)) == 0:
        raise Stop("the imatrix was not used")
    listed = re.search(r"(\d+) quantizable tensors have no imatrix data", log)
    missing = int(listed.group(1)) if listed else log.count("did not find imatrix data for")
    return int(loaded.group(1)), missing


def need_space(folder: Path, size: int) -> None:
    existing = next(p for p in (folder, *folder.parents) if p.exists())
    free = shutil.disk_usage(existing).free
    if free < size:
        raise Stop(f"{existing} has {free / 1e9:.1f} GB free and {size / 1e9:.1f} GB is needed")


def publish(part: Path, final: Path) -> None:
    """Give a finished file its name."""
    if final.exists():
        raise Stop(f"{final} already exists")
    part.rename(final)


def backup(source: Path, folder: Path) -> str:
    """Copy `source` into `folder`, unless it is there, and check the copy."""
    folder.mkdir(parents=True, exist_ok=True)
    copy = folder / source.name
    if not copy.exists():
        need_space(folder, source.stat().st_size)
        shutil.copyfile(source, copy.with_name(copy.name + ".part"))
        copy.with_name(copy.name + ".part").rename(copy)
    sha = digest(source)
    if digest(copy) != sha:
        raise Stop(f"{copy}: checksum differs from {source}")
    return sha
