"""The image stage saves one picture per prompt, and the blind copies hide the models."""
from __future__ import annotations

import base64
import json
from pathlib import Path
from typing import Any

from common import manifest
from common.results import Results
from graders import blind
from stages import images
from tests.support import TempTest

PNG = b"\x89PNG\r\n\x1a\nfake"


class FakeServer:
    api = "http://test"

    def __init__(self, fail: bool = False, alive: bool = True) -> None:
        self.fail, self.up = fail, alive
        self.sent: list[dict[str, Any]] = []
        self.memory: list[tuple[str, str]] = []

    def alive(self) -> bool:
        return self.up

    def send(self, url: str, body: Any = None) -> Any:
        self.sent.append({"url": url, **body})
        if self.fail:
            raise RuntimeError("boom")
        return {"data": [{"b64_json": base64.b64encode(PNG).decode(), "seed": body["seed"],
                          "width": 1024, "height": 1024}]}

    def gpu_memory(self, model: str, step: str) -> None:
        self.memory.append((model, step))


class ImagesRunTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.results = Results(self.top, "run-1")
        self.results.create()
        Results(self.top, "run-2").create()

    def test_prompts_are_original_files_with_no_outside_downloads(self) -> None:
        names = images.names()
        self.assertGreaterEqual(len(names), 6)
        self.assertEqual(names, sorted(names))
        for text in images.texts().values():
            self.assertNotIn("http", text)
        self.assertEqual(sorted(images.texts(["portrait"])), ["image-portrait"])
        with self.assertRaises(ValueError):
            images.texts(["nope"])

    def test_each_prompt_is_one_request_with_a_fixed_seed_and_size(self) -> None:
        server = FakeServer()
        images.ImagesRun(server, self.results, ["portrait", "landscape"], seed=7,  # type: ignore[arg-type]
                         size="512x512").check("flux")
        self.assertEqual([(s["model"], s["seed"], s["size"], s["n"]) for s in server.sent],
                         [("flux", 7, "512x512", 1)] * 2)
        self.assertTrue(all(s["url"].endswith("/v1/images/generations") for s in server.sent))
        self.assertTrue(all(s["response_format"] == "b64_json" for s in server.sent))

    def test_a_style_is_sent_only_when_asked_for(self) -> None:
        server = FakeServer()
        images.ImagesRun(server, self.results, ["portrait"]).check("flux")  # type: ignore[arg-type]
        images.ImagesRun(server, Results(self.top, "run-2"), ["portrait"],  # type: ignore[arg-type]
                         lora="fast").check("flux")
        self.assertNotIn("lora", server.sent[0])
        self.assertEqual(server.sent[1]["lora"], {"name": "fast"})

    def test_pictures_and_timing_rows_are_saved_per_prompt(self) -> None:
        server = FakeServer()
        images.ImagesRun(server, self.results, ["portrait"]).check("flux")  # type: ignore[arg-type]
        saved = self.results.folder / "flux" / "portrait" / "image.png"
        self.assertEqual(saved.read_bytes(), PNG)
        (row,) = [r for r in self.results.rows() if r["step"] == "image-portrait"]
        self.assertEqual((row["width"], row["height"]), (1024, 1024))
        self.assertIn("wall_s", row)

    def test_memory_is_read_once_after_the_first_picture(self) -> None:
        server = FakeServer()
        images.ImagesRun(server, self.results, ["portrait", "landscape"]).check("flux")  # type: ignore[arg-type]
        self.assertEqual(server.memory, [("flux", "memory-after-image")])

    def test_a_failed_request_is_recorded_and_the_next_prompt_still_runs(self) -> None:
        server = FakeServer(fail=True)
        images.ImagesRun(server, self.results, ["portrait", "landscape"]).check("flux")  # type: ignore[arg-type]
        errors = [r for r in self.results.rows() if "error" in r]
        self.assertEqual(len(errors), 2)

    def test_a_dead_server_stops_the_run(self) -> None:
        server = FakeServer(fail=True, alive=False)
        with self.assertRaises(RuntimeError):
            images.ImagesRun(server, self.results, ["portrait"]).check("flux")  # type: ignore[arg-type]


class BlindImagesTest(TempTest):
    def test_copies_are_shuffled_and_keyed(self) -> None:
        for model in ("big", "small"):
            self.write(f"run/{model}/portrait/image.png", f"picture of {model}")
        out = self.top / "blind"
        key = blind.copy_images(out, [self.top / "run"], ["portrait"])
        self.assertEqual(sorted(key.values()), ["big", "small"])
        for folder, model in key.items():
            self.assertEqual((out / folder / "image.png").read_text("utf-8"), f"picture of {model}")
        self.assertEqual(json.loads((self.top / "blind.key.json").read_text("utf-8")), key)

    def test_no_pictures_is_an_error(self) -> None:
        with self.assertRaises(ValueError):
            blind.copy_images(self.top / "blind", [self.top], ["portrait"])


class MediaManifestTest(TempTest):
    def test_a_media_model_lists_its_files_by_name_with_a_checksum(self) -> None:
        weights = self.top / "private-folder" / "model.gguf"
        weights.parent.mkdir()
        weights.write_bytes(b"abc")
        config = {"media": {"models": [{"name": "flux", "args": [
            "--diffusion-model", str(weights), "--steps", "4", "--cfg-scale", "1"]}]}}
        described = manifest.build("images", config, "config.toml", ["flux"], 1, {"p": "x"},
                                   extra={}, digest=lambda path: "sum-" + path.name)
        model = described["models"]["flux"]
        self.assertEqual(model["sha256"], {"model.gguf": "sum-model.gguf"})
        self.assertNotIn("private-folder", json.dumps(described))
        self.assertIn("--steps", json.dumps(model["entry"]))

    def test_a_missing_media_file_is_listed_without_a_checksum(self) -> None:
        config = {"media": {"models": [{"name": "flux", "args": [
            "--vae", str(Path(self.top) / "gone.safetensors")]}]}}
        described = manifest.build("images", config, "config.toml", ["flux"], 1, {},
                                   extra={}, digest=lambda path: "x")
        self.assertEqual(described["models"]["flux"]["sha256"], {})
