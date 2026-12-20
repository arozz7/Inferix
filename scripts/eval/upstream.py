"""Compare local model files with what Hugging Face lists now, so a re-uploaded model is
noticed before results are compared.

    python upstream.py unsloth/Qwen4-35B-A3B-GGUF  path/to/file.gguf [more files]

Reads the public listing without a token. A file matches when its sha256 equals the
listing's. Hashes are cached next to the results (see common/manifest.py).
"""
from __future__ import annotations

import argparse
import json
import sys
import urllib.request
from collections.abc import Mapping, Sequence
from pathlib import Path

from common import manifest

API = "https://huggingface.co/api/models/{repo}"


def listing(repo: str) -> tuple[str, dict[str, str]]:
    """The repo's current revision and the sha256 of each of its .gguf files, by name."""
    def get(url: str) -> object:
        with urllib.request.urlopen(url, timeout=60) as reply:  # noqa: S310 (fixed https host)
            return json.load(reply)

    info = get(API.format(repo=repo))
    files = get(API.format(repo=repo) + "/tree/main?recursive=1")
    hashes = {Path(f["path"]).name: f["lfs"]["oid"] for f in files  # type: ignore[union-attr]
              if f["path"].endswith(".gguf") and "lfs" in f}
    return info["sha"], hashes  # type: ignore[index]


def compare(local: Mapping[str, str | None], remote: Mapping[str, str]) -> dict[str, str]:
    """`same`, `changed`, `not listed` or `no file` for each local file name."""
    return {name: ("no file" if digest is None else "not listed" if name not in remote
                   else "same" if digest == remote[name] else "changed")
            for name, digest in local.items()}


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("repo")
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument("--cache", type=Path, default=None, help="hash cache (JSON)")
    options = parser.parse_args(argv)
    revision, remote = listing(options.repo)
    local = {f.name: manifest.file_digest(f, options.cache) for f in options.files}
    print(f"{options.repo} now at revision {revision}")
    for name, state in compare(local, remote).items():
        print(f"  {state:10} {name}  {local[name]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
