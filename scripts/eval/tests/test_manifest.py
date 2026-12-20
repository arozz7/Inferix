"""The run manifest says what produced a result, without secrets or folder names."""
from __future__ import annotations

import hashlib
import json
import tomllib

from common import manifest
from tests.support import TempTest

CONFIG = """
[server]
api_key = "secret-one"
[backend]
binary_path = "C:/Users/someone/llama/llama-server.exe"
extra_flags = ["--api-key", "secret-two", "--hf-token=secret-three", "--parallel", "1"]
hf_token = "secret-four"
[model]
context_size = 100
[[models]]
name = "small"
path = "C:/Users/someone/models/small-Q8.gguf"
context_size = 4096
[models.load]
extra_flags = ["--api-key-file", "C:/Users/someone/key.txt"]
"""


class ManifestTest(TempTest):
    def build(self, prompt: str = "do it") -> dict[str, object]:
        return manifest.build("sweep", tomllib.loads(CONFIG), "config.toml", ["small"], 1,
                              {"debug": prompt}, version=lambda binary: "build 1", extra={})

    def test_manifest_holds_no_secret(self) -> None:
        text = json.dumps(self.build())
        for hidden in ("secret-", "someone", "key.txt"):
            self.assertNotIn(hidden, text)

    def test_manifest_names_what_ran(self) -> None:
        model = self.build()["models"]["small"]  # type: ignore[index]
        self.assertEqual(model["file"], "small-Q8.gguf")
        self.assertEqual(model["llama_server"], "build 1")
        self.assertEqual(model["entry"]["context_size"], 4096)
        self.assertIsNone(model["size_bytes"])
        self.assertEqual(model["sha256"], {"small-Q8.gguf": None})

    def test_patterns_are_kept_and_only_paths_are_cut(self) -> None:
        pattern = r"blk\.(\d+)\.ffn_.*=CPU"
        flags = ["-ot", pattern, "--chat-template-file=C:/Users/someone/t.jinja",
                 "/home/someone/m", "sub/other.gguf", "org/model"]
        self.assertEqual(manifest.clean({"extra_flags": flags})["extra_flags"],
                         ["-ot", pattern, "--chat-template-file=t.jinja", "m",
                          "other.gguf", "org/model"])

    def test_changed_prompt_changes_its_hash(self) -> None:
        first, second = self.build("do it"), self.build("do it now")
        self.assertNotEqual(first["prompts"], second["prompts"])

    def test_line_endings_do_not_change_the_hash(self) -> None:
        self.assertEqual(manifest.text_hash("a\r\nb\n"), manifest.text_hash("a\nb\n"))

    def test_digest_is_cached_until_the_file_changes(self) -> None:
        file, cache = self.top / "m.gguf", self.top / "hash-cache.json"
        file.write_bytes(b"one")
        first = manifest.file_digest(file, cache)
        self.assertEqual(first, hashlib.sha256(b"one").hexdigest())
        cache.write_text(cache.read_text().replace(first, "cached"))
        self.assertEqual(manifest.file_digest(file, cache), "cached")
        file.write_bytes(b"three")
        self.assertEqual(manifest.file_digest(file, cache), hashlib.sha256(b"three").hexdigest())

    def test_split_model_and_projector_are_all_listed(self) -> None:
        for name in ("big-00001-of-00002.gguf", "big-00002-of-00002.gguf", "other.gguf"):
            (self.top / name).write_bytes(b"x")
        entry = {"path": str(self.top / "big-00001-of-00002.gguf"), "mmproj_path": "p.gguf"}
        self.assertEqual([f.name for f in manifest.model_files(entry)],
                         ["big-00001-of-00002.gguf", "big-00002-of-00002.gguf", "p.gguf"])
