"""Tests for the quantizing tool. No network and no llama.cpp needed.

python -B -m unittest discover -s scripts/quantize
"""
import json
import os
import shutil
import tempfile
import time
import unittest
from pathlib import Path

import imatrix
import originals
import steps


class Folder(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.root, True)

    def file(self, name, text="x"):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path


class Originals(Folder):
    def model(self, **sizes):
        files = [{"rfilename": n, "size": s} for n, s in sizes.items()]
        self.file("m/backup-manifest.json", json.dumps({"files": files}))
        return self.root / "m"

    def test_a_manifest_alone_does_not_make_a_download_complete(self):
        folder = self.model(**{"config.json": 1, "model.safetensors": 1})
        self.file("m/config.json")

        self.assertIn("model.safetensors", originals.problem(folder))
        self.file("m/model.safetensors", "longer than listed")
        self.assertIn("model.safetensors", originals.problem(folder))
        self.file("m/model.safetensors")
        self.assertIsNone(originals.problem(folder))

    def test_a_partial_file_means_incomplete(self):
        folder = self.model(**{"config.json": 1})
        self.file("m/config.json")
        self.file("m/model.safetensors.part")

        self.assertIn(".part", originals.problem(folder))

    def test_a_folder_without_a_manifest_needs_a_config_and_weights(self):
        self.file("m/config.json")

        self.assertIn("safetensors", originals.problem(self.root / "m"))
        self.file("m/model.safetensors")
        self.assertIsNone(originals.problem(self.root / "m"))

    def test_every_file_the_weight_index_names_must_be_there(self):
        self.file("m/config.json")
        self.file("m/model-1.safetensors")
        index = {"weight_map": {"a": "model-1.safetensors", "b": "model-2.safetensors"}}
        self.file("m/model.safetensors.index.json", json.dumps(index))

        self.assertIn("model-2.safetensors", originals.problem(self.root / "m"))
        self.file("m/model-2.safetensors")
        self.assertIsNone(originals.problem(self.root / "m"))

    def test_an_unfinished_hf_download_is_incomplete(self):
        self.file("m/config.json")
        self.file("m/model.safetensors")
        self.file("m/.cache/huggingface/download/x.incomplete")

        self.assertIn("incomplete", originals.problem(self.root / "m"))

    def test_the_source_is_named_by_revision_or_by_folder(self):
        self.file("m/backup-manifest.json", json.dumps({"repo": "o/n", "revision": "r1", "files": []}))
        self.file("other/config.json")

        self.assertEqual(originals.identity(self.root / "m"), {"repo": "o/n", "revision": "r1"})
        self.assertEqual(
            originals.identity(self.root / "other"), {"folder": str((self.root / "other").resolve())}
        )

    def test_only_a_recently_written_partial_file_counts_as_a_running_download(self):
        part = self.file("a/b/model.part")

        self.assertTrue(originals.another_download(self.root))
        old = time.time() - 3600
        os.utime(part, (old, old))
        self.assertFalse(originals.another_download(self.root))

    def test_an_incomplete_model_is_not_fetched_while_another_download_writes(self):
        self.file("org/name/config.json")
        self.file("org/other/model.part")

        with self.assertRaisesRegex(steps.Stop, "download"):
            originals.find("org/name", self.root)

    def test_a_file_name_cannot_leave_its_folder(self):
        with self.assertRaises(steps.Stop):
            originals.fetch("org/name", "rev", {"rfilename": "../x", "size": 1}, self.root / "m")


class Imatrix(unittest.TestCase):
    def listing(self, base, *names):
        return {"cardData": {"base_model": base}, "siblings": [{"rfilename": n} for n in names]}

    def test_only_known_publishers_are_asked(self):
        asked = imatrix.publishers("Org/Name")

        self.assertEqual(
            asked,
            ["unsloth/Name-GGUF", "bartowski/Org_Name-GGUF", "bartowski/Name-GGUF", "Org/Name-GGUF"],
        )

    def test_a_file_is_taken_when_it_was_made_from_this_model(self):
        listing = self.listing(["org/name"], "README.md", "name-Q4.gguf", "imatrix_unsloth.gguf_file")

        self.assertEqual(imatrix.pick("Org/Name", listing), "imatrix_unsloth.gguf_file")

    def test_a_file_made_from_the_parent_of_a_changed_model_is_not_taken(self):
        listing = self.listing("meta/stock", "stock-imatrix.gguf")

        self.assertIsNone(imatrix.pick("someone/stock-Uncensored", listing))

    def test_no_imatrix_file_gives_nothing(self):
        self.assertIsNone(imatrix.pick("o/n", self.listing("o/n", "n-Q4.gguf")))


class Steps(Folder):
    def test_the_converter_must_match_the_build(self):
        steps.check_version(Path("x/llama.cpp-b13865"), "version: 1.3.0 (build 13865, commit f)")

        with self.assertRaisesRegex(steps.Stop, "13489"):
            steps.check_version(Path("x/llama.cpp-b13865"), "version: 1 (build 13489, commit f)")

    def test_model_code_is_refused_unless_allowed(self):
        self.file("modeling_x.py")

        with self.assertRaisesRegex(steps.Stop, "modeling_x.py"):
            steps.check_model_code(self.root, allow=False)
        steps.check_model_code(self.root, allow=True)

    def test_commands(self):
        convert = steps.convert_command("py", Path("c"), Path("m"), Path("o.gguf"), mmproj=True)
        quantize = steps.quantize_command(Path("l"), Path("f.gguf"), Path("q.part"), "Q6_K", Path("i"))
        bare = steps.quantize_command(Path("l"), Path("f.gguf"), Path("q.part"), "Q8_0", None)

        self.assertEqual(
            convert,
            ["py", "-s", "-E", "-B", "-X", "utf8", str(Path("c/convert_hf_to_gguf.py")),
             "m", "--outfile", "o.gguf", "--outtype", "auto", "--mmproj"],
        )
        self.assertEqual(quantize[1:], ["--imatrix", "i", "f.gguf", "q.part", "Q6_K"])
        self.assertEqual(bare[1:], ["f.gguf", "q.part", "Q8_0"])
        self.assertNotIn("--allow-requantize", quantize)

    def test_the_converter_runs_offline_with_its_own_gguf(self):
        env = steps.converter_env({"NO_LOCAL_GGUF": "1", "PATH": "p"}, Path("t"))

        self.assertNotIn("NO_LOCAL_GGUF", env)
        self.assertEqual((env["HF_HUB_OFFLINE"], env["TEMP"], env["PATH"]), ("1", "t", "p"))

    def test_space_is_checked_before_writing(self):
        steps.need_space(self.root / "not-yet", 1)

        with self.assertRaisesRegex(steps.Stop, "free"):
            steps.need_space(self.root, 1 << 62)

    def test_work_is_reused_only_for_the_same_source(self):
        work = self.root / "work"
        steps.claim(work, {"repo": "o/n", "revision": "r1"}, [])
        steps.claim(work, {"repo": "o/n", "revision": "r1"}, [])

        with self.assertRaisesRegex(steps.Stop, "--name"):
            steps.claim(work, {"repo": "o/n", "revision": "r2"}, [])

    def test_files_of_unknown_origin_are_not_reused(self):
        made = self.file("work/n-full.gguf")

        with self.assertRaisesRegex(steps.Stop, "--name"):
            steps.claim(self.root / "work", {"repo": "o/n", "revision": "r1"}, [made])

    def test_nothing_is_overwritten(self):
        part, final = self.file("q.part", "new"), self.file("q.gguf", "old")

        with self.assertRaisesRegex(steps.Stop, "exists"):
            steps.publish(part, final)
        self.assertEqual(final.read_text(), "old")

    def test_a_backup_is_checked_against_its_source(self):
        source = self.file("q.gguf", "weights")

        self.assertEqual(steps.backup(source, self.root / "b"), steps.digest(source))
        (self.root / "b/q.gguf").write_text("damaged")
        with self.assertRaisesRegex(steps.Stop, "checksum"):
            steps.backup(source, self.root / "b")

    def test_the_quantizer_log_says_whether_the_imatrix_was_used(self):
        good = "load: loaded 300 importance matrix entries from i computed on 5 chunks"

        self.assertEqual(steps.imatrix_report(good), (300, 0))
        self.assertEqual(steps.imatrix_report(good + "\n== did not find imatrix data for a")[1], 1)
        self.assertEqual(steps.imatrix_report(good + "\nW 12 quantizable tensors have no imatrix data:")[1], 12)
        with self.assertRaisesRegex(steps.Stop, "imatrix"):
            steps.imatrix_report("quantizing")

    def test_the_size_estimate_is_read_from_a_dry_run(self):
        self.assertEqual(steps.quant_bytes("x: quant size  =  2.00 MiB ( 4 BPW)"), 2 * 1024 * 1024)


if __name__ == "__main__":
    unittest.main()
