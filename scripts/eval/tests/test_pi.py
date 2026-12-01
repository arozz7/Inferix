"""Each Pi run gets its own agent folder with only the test server in it."""
from __future__ import annotations

import json

from common import pi
from tests.support import TempTest


class AgentFolderTest(TempTest):
    def test_agent_folder_gets_search_tools(self) -> None:
        self.write("bin/rg.exe", "rg")
        self.write("bin/fd.exe", "fd")
        agent = pi.agent_folder(self.top / "agent", "http://127.0.0.1:7432/v1", "small", 4096,
                                search_tools=self.top / "bin")
        self.assertEqual({p.name for p in (agent / "bin").iterdir()}, {"rg.exe", "fd.exe"})
        provider = json.loads((agent / "models.json").read_text("utf-8"))["providers"]
        self.assertEqual(list(provider), ["local-server"])
        self.assertEqual(provider["local-server"]["apiKey"], "none")
        self.assertEqual(provider["local-server"]["models"][0]["contextWindow"], 4096)

    def test_missing_search_tool_is_refused(self) -> None:
        self.write("bin/rg.exe", "rg")
        with self.assertRaisesRegex(pi.PiError, "fd"):
            pi.agent_folder(self.top / "agent", "u", "small", 1, search_tools=self.top / "bin")

    def test_command_has_no_extensions_and_only_the_named_tools(self) -> None:
        command = pi.command("pi", "small", "read,ls", self.top, "do it", resume=True)
        self.assertEqual(command[command.index("--tools") + 1], "read,ls")
        self.assertIn("--no-extensions", command)
        self.assertEqual(command[-3:], ["-p", "-c", "do it"])

    def test_environment_is_offline_and_isolated(self) -> None:
        environment = pi.environment(self.top / "agent")
        self.assertEqual(environment["PI_OFFLINE"], "1")
        self.assertEqual(environment["PI_CODING_AGENT_DIR"], str(self.top / "agent"))
