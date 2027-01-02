"""The original weights of a model: found on disk, or downloaded with checksums."""
import json
import shutil
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import steps

HUB = "https://huggingface.co"
MANIFEST = "backup-manifest.json"
OTHER_FORMATS = (".bin", ".pt", ".pth", ".ckpt", ".gguf", ".onnx", ".msgpack", ".h5")
# A partial file written this recently means another download is still running.
BUSY_SECONDS = 15 * 60


def api(repo: str) -> dict | None:
    """The Hugging Face listing of `repo`, or None when it cannot be read without a login."""
    try:
        with urllib.request.urlopen(f"{HUB}/api/models/{repo}?blobs=true", timeout=60) as reply:
            return json.load(reply)
    except urllib.error.HTTPError as error:
        if error.code in (401, 403, 404):
            return None
        raise


def problem(folder: Path) -> str | None:
    """Why `folder` is not a complete set of original weights, or None when it is."""
    if not (folder / "config.json").exists() and not (folder / MANIFEST).exists():
        return "no config.json"
    parts = next(folder.rglob("*.part"), None)
    if parts:
        return f"{parts.name}: a .part file is left over from an unfinished download"
    unfinished = next(folder.rglob("*.incomplete"), None)
    if unfinished:
        return f"{unfinished.name}: an 'hf download' here has not finished (incomplete file)"
    index = folder / "model.safetensors.index.json"
    if index.exists():
        for name in sorted(set(json.loads(index.read_text(encoding="utf-8"))["weight_map"].values())):
            if not (folder / name).exists():
                return f"{name} is missing"
    if (folder / MANIFEST).exists():
        for item in json.loads((folder / MANIFEST).read_text(encoding="utf-8"))["files"]:
            path, size = folder / item["rfilename"], item.get("size") or 0
            if not path.exists() or path.stat().st_size != size:
                return f"{item['rfilename']} is missing or has the wrong size"
        return None
    return None if next(folder.glob("*.safetensors"), None) else "no safetensors files"


def identity(folder: Path) -> dict:
    """What the weights in `folder` are: the downloaded revision, else the folder itself."""
    if (folder / MANIFEST).exists():
        manifest = json.loads((folder / MANIFEST).read_text(encoding="utf-8"))
        if "revision" in manifest:
            return {"repo": manifest.get("repo"), "revision": manifest["revision"]}
    return {"folder": str(folder.resolve())}


def another_download(originals: Path) -> bool:
    now = time.time()
    return any(now - part.stat().st_mtime < BUSY_SECONDS for part in originals.rglob("*.part"))


def find(source: str, originals: Path) -> Path:
    """The folder with the weights of `source`: a folder, or a Hugging Face repo."""
    if Path(source).is_dir():
        why = problem(Path(source))
        if why:
            raise steps.Stop(f"{source}: {why}")
        return Path(source)
    if source.count("/") != 1 or ".." in source or "\\" in source:
        raise steps.Stop(f"{source} is neither a folder nor an org/name repo")
    folder = originals / source
    if folder.exists() and problem(folder) is None:
        return folder
    if another_download(originals):
        raise steps.Stop(f"{source} is not complete and another download is writing; try later")
    download(source, folder)
    return folder


def download(repo: str, folder: Path) -> None:
    note = folder / MANIFEST
    if note.exists():
        manifest = json.loads(note.read_text(encoding="utf-8"))  # stay on the pinned revision
    else:
        listing = api(repo)
        if listing is None or listing.get("gated"):
            raise steps.Stop(
                f"{repo} needs a signed-in account. Download it with 'hf download {repo} "
                f"--local-dir {folder}', then run this again."
            )
        files = listing["siblings"]
        if any(f["rfilename"].endswith(".safetensors") for f in files):
            files = [f for f in files if not f["rfilename"].endswith(OTHER_FORMATS)]
        manifest = {"repo": repo, "revision": listing["sha"], "files": files}
        steps.need_space(folder, sum(f.get("size") or 0 for f in files))
        folder.mkdir(parents=True, exist_ok=True)
        note.write_text(json.dumps(manifest, indent=1), encoding="utf-8")
    for item in manifest["files"]:
        print(f"  fetching {item['rfilename']}", flush=True)
        fetch(repo, manifest["revision"], item, folder)


def fetch(repo: str, revision: str, item: dict, folder: Path) -> Path:
    """Download one file, resuming a partial one, and check its size and SHA256."""
    name, size = item["rfilename"], item.get("size") or 0
    want = (item.get("lfs") or {}).get("sha256")
    target = (folder / name).resolve()
    if not target.is_relative_to(folder.resolve()):
        raise steps.Stop(f"unsafe file name: {name}")
    if target.exists() and target.stat().st_size == size:
        return target
    target.parent.mkdir(parents=True, exist_ok=True)
    part = target.with_name(target.name + ".part")
    have = part.stat().st_size if part.exists() else 0
    have = have if have <= size else 0
    if have < size or not part.exists():
        url = f"{HUB}/{repo}/resolve/{revision}/{urllib.parse.quote(name)}"
        request = urllib.request.Request(url, headers={"Range": f"bytes={have}-"} if have else {})
        with urllib.request.urlopen(request, timeout=120) as reply:
            with part.open("ab" if have and reply.status == 206 else "wb") as out:
                shutil.copyfileobj(reply, out, 8 << 20)
    if part.stat().st_size != size:
        raise steps.Stop(f"{name} came out short; run again to resume")
    if want and steps.digest(part) != want:
        part.unlink()  # our own partial download, and it is wrong
        raise steps.Stop(f"{name}: checksum mismatch; run again")
    part.replace(target)
    return target
