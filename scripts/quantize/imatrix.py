"""The publisher's importance matrix for a model."""
from pathlib import Path

import originals
import steps


def publishers(repo: str) -> list[str]:
    """Where an imatrix for `repo` is looked for, most trusted first."""
    org, name = repo.split("/")
    return [
        f"unsloth/{name}-GGUF",
        f"bartowski/{org}_{name}-GGUF",
        f"bartowski/{name}-GGUF",
        f"{org}/{name}-GGUF",
    ]


def pick(repo: str, listing: dict) -> str | None:
    """The imatrix file in `listing`, only if the listing says it was made from `repo`.
    One made from a parent or a sibling of the model measures different weights."""
    base = (listing.get("cardData") or {}).get("base_model") or []
    base = [base] if isinstance(base, str) else base
    if repo.lower() not in (b.lower() for b in base):
        return None
    names = (f["rfilename"] for f in listing.get("siblings", []))
    return next((n for n in names if "imatrix" in n.lower() and not n.endswith(".md")), None)


def find(repo: str, work: Path) -> Path:
    """Download the imatrix for `repo` into `work`."""
    for publisher in publishers(repo):
        listing = originals.api(publisher)
        name = listing and pick(repo, listing)
        if name:
            print(f"imatrix: {publisher}/{name}")
            item = next(f for f in listing["siblings"] if f["rfilename"] == name)
            return originals.fetch(publisher, listing["sha"], item, work / publisher)
    raise steps.Stop(
        f"no imatrix made from {repo} was found. Give one with --imatrix FILE, "
        "or use --no-imatrix."
    )
