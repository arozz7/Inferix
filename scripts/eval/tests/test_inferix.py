"""The test copy of the config, the server guard and the result rows."""
from __future__ import annotations

import socket
import tomllib
from pathlib import Path
from typing import Any

from common import inferix
from common.results import Results
from tests.support import TempTest

CONFIG = """
[server]
host = "0.0.0.0"
port = 7432
api_key         = "not-a-real-key"
[backend]
binary_path = "C:/llama/llama-server.exe"
internal_port = 7433
[model]
model_path = "C:/models/a.gguf"
model_idle_timeout_secs = 1800   # idle time
[logging]
log_dir = "logs"
[[models]]
name = "small"
path = "C:/models/small-Q8.gguf"
context_size = 4096
"""


class ConfigCopyTest(TempTest):
    def test_config_copy_has_no_api_key_and_listens_locally(self) -> None:
        text = inferix.config_copy(CONFIG, self.top / "logs")
        copy = tomllib.loads(text)
        self.assertEqual(copy["server"]["host"], "127.0.0.1")
        self.assertNotIn("api_key", copy["server"])
        self.assertNotIn("not-a-real-key", text)
        self.assertEqual(copy["model"]["model_idle_timeout_secs"], 0)
        self.assertEqual(copy["logging"]["log_dir"], (self.top / "logs").as_posix())

    def test_the_repository_example_config_can_be_copied(self) -> None:
        example = Path(__file__).parents[3] / "config.example.toml"
        copy = tomllib.loads(inferix.config_copy(example.read_text("utf-8"), self.top))
        self.assertEqual(copy["logging"]["log_dir"], self.top.as_posix())

    def test_indented_key_is_removed_too(self) -> None:
        text = inferix.config_copy(CONFIG.replace("api_key", "   api_key"), self.top)
        self.assertNotIn("not-a-real-key", text)

    def test_key_written_another_way_stops_the_copy(self) -> None:
        odd = CONFIG.replace('api_key         = "not-a-real-key"',
                             '"api_key" = "not-a-real-key"')
        with self.assertRaises(inferix.ServerError):
            inferix.config_copy(odd, self.top)


class ResultsTest(TempTest):
    def test_rows_are_appended(self) -> None:
        results = Results(self.top, "run-1")
        results.create()
        results.record("small", "load", wall_s=1.5)
        self.assertEqual([(r["model"], r["wall_s"]) for r in results.rows()], [("small", 1.5)])

    def test_used_folder_is_refused(self) -> None:
        results = Results(self.top, "run-1")
        results.create()
        results.record("small", "load")
        with self.assertRaisesRegex(ValueError, "new results name"):
            Results(self.top, "run-1").create()

    def test_name_cannot_leave_the_results_folder(self) -> None:
        for name in ("..", "a/b", "a\\b", "C:/x", ""):
            with self.assertRaises(ValueError):
                Results(self.top, name)

    def test_model_folder_is_a_plain_name(self) -> None:
        results = Results(self.top, "run-1")
        self.assertEqual(results.model_folder("org/model v2").name, "org_model_v2")


class ServerTest(TempTest):
    def server(self, **options: Any) -> inferix.Inferix:
        self.write("repo/config.toml", CONFIG)
        results = Results(self.top / "results", "run-1")
        results.create()
        return inferix.Inferix(self.top / "repo", results, **options)

    def test_refuses_when_a_server_is_running(self) -> None:
        with socket.socket() as other:
            other.bind(("127.0.0.1", 0))
            other.listen()
            server = self.server()
            server.ports = (other.getsockname()[1],)
            with self.assertRaisesRegex(inferix.ServerError, "already running"):
                with server.running():
                    self.fail("must not start")
            self.assertIsNone(server.process)

    def test_chat_row_from_a_reply(self) -> None:
        sent: list[tuple[str, Any]] = []

        def fake(url: str, body: Any = None) -> Any:
            sent.append((url, body))
            return {"timings": {"prompt_n": 3, "cache_n": 1, "prompt_per_second": 10.04,
                                "predicted_n": 5, "predicted_per_second": 20.006,
                                "draft_n": 4, "draft_n_accepted": 2},
                    "choices": [{"finish_reason": "stop", "message": {"content": "hi"}}]}

        row, message = self.server(send=fake).chat("small", "short", [], 8, seed=7)
        self.assertEqual(message["content"], "hi")
        self.assertEqual((row["prefill_tps"], row["decode_tps"], row["finish"], row["draft_ok"]),
                         (10.0, 20.01, "stop", 2))
        self.assertEqual(sent[0][0], "http://127.0.0.1:7432/v1/chat/completions")
        self.assertEqual(sent[0][1]["seed"], 7)

    def test_wrong_loaded_model_is_an_error(self) -> None:
        def fake(url: str, body: Any = None) -> Any:
            if url.endswith("/status"):
                return {"model": "a"}
            return {"timings": {"prompt_n": 1, "prompt_per_second": 1, "predicted_n": 1,
                                "predicted_per_second": 1}, "choices": [{"message": {}}]}

        with self.assertRaisesRegex(inferix.ServerError, "wanted small-Q8"):
            self.server(send=fake).loaded("small")

    def test_unknown_model_is_named(self) -> None:
        with self.assertRaisesRegex(inferix.ServerError, "other"):
            self.server().require(["small", "other"])
