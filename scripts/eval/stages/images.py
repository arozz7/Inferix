"""One picture per prompt from each image model, same seed and size, with its time.

Each picture is saved as `<model>/<prompt>/image.png`. Nothing is scored here: shuffle
the pictures with `images blind`, rank them by eye, then read the key.
"""
from __future__ import annotations

import base64
import time
from collections.abc import Sequence
from pathlib import Path

from common.inferix import Inferix
from common.results import Results

FOLDER = Path(__file__).resolve().parent.parent / "prompts" / "images"
SEED = 42
SIZE = "1024x1024"


def names() -> list[str]:
    return sorted(path.stem for path in FOLDER.glob("*.txt"))


def texts(chosen: Sequence[str] | None = None) -> dict[str, str]:
    wanted = list(chosen) if chosen else names()
    unknown = [name for name in wanted if name not in names()]
    if unknown:
        raise ValueError(f"unknown image prompts: {unknown}")
    return {f"image-{name}": (FOLDER / f"{name}.txt").read_text(encoding="utf-8").strip()
            for name in wanted}


class ImagesRun:
    def __init__(self, server: Inferix, results: Results, chosen: Sequence[str] | None = None,
                 seed: int = SEED, size: str = SIZE, lora: str | None = None) -> None:
        self.server, self.results = server, results
        self.lora = lora
        self.seed, self.size = seed, size
        self.prompts = texts(chosen)

    def check(self, model: str) -> None:
        folder = self.results.model_folder(model)
        folder.mkdir()
        measured = False
        for key, prompt in self.prompts.items():
            started = time.time()
            body = {"model": model, "prompt": prompt, "n": 1, "seed": self.seed,
                    "size": self.size, "response_format": "b64_json"}
            if self.lora:
                body["lora"] = {"name": self.lora}
            try:
                reply = self.server.send(self.server.api + "/v1/images/generations", body)
                picture = reply["data"][0]
                encoded = base64.b64decode(picture["b64_json"])
            except Exception as error:
                self.results.record(model, key, error=repr(error)[:500])
                if not self.server.alive():
                    raise
                continue
            wall = round(time.time() - started, 1)
            target = folder / key.removeprefix("image-")
            target.mkdir()
            (target / "image.png").write_bytes(encoded)
            self.results.record(model, key, wall_s=wall, seed=self.seed,
                                width=picture.get("width"), height=picture.get("height"),
                                bytes=len(encoded), includes_load=not measured)
            if not measured:
                self.server.gpu_memory(model, "memory-after-image")
                measured = True
