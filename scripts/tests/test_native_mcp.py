"""Verify real Spikard MCP tools and code generation against an explicit executable."""

import importlib.util
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class NativeMcpTests(unittest.IsolatedAsyncioTestCase):
    """Exercise the generated adapter and actual product process."""

    def setUp(self) -> None:
        """Require the fixture rather than letting an absent binary pass quietly."""
        executable = os.environ.get("SPIKARD_TEST_BIN")
        assert executable and Path(executable).is_file(), "Set SPIKARD_TEST_BIN to a verified MCP executable"
        spec = importlib.util.spec_from_file_location(
            "native_adapter", ROOT / "plugin/.hermes/plugins/spikard/hermes.py"
        )
        assert spec is not None and spec.loader is not None
        self.adapter = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.adapter)
        self.adapter.CLI_COMMAND = executable

        directory = tempfile.TemporaryDirectory(prefix="spikard-native-mcp-")
        self.addCleanup(directory.cleanup)
        self.project = Path(directory.name)
        usage = subprocess.run([executable, "mcp", "--help"], check=True, capture_output=True, text=True, timeout=60)
        # Releases up to 0.17 have no project root and refuse the option. ~keep
        if "--root" in usage.stdout:
            self.adapter.SERVER_ARGUMENTS = ["mcp", "--root", str(self.project)]

    async def test_should_expose_exactly_the_tools_of_the_bridge(self) -> None:
        """Require the names from the live server and the SQL request fields.

        SPIKARD_TEST_PUBLISHED marks the CLI of the last release. It may lack the tools added since, and a test of
        spikard-cli compares the bridge with the current ones.
        """
        result = await self.adapter.call_tool({"tool": "list_tools"})
        names = {tool["name"] for tool in result.get("tools", [])}
        if os.environ.get("SPIKARD_TEST_PUBLISHED"):
            assert {"init_project", "generate_openapi", "generate_sql", "get_features"} <= names, result
        else:
            assert sorted(names) == sorted(self.adapter.TOOL_NAMES), result
        sql = next(tool for tool in result["tools"] if tool["name"] == "generate_sql")
        assert {"queries", "schema"} <= set(sql["inputSchema"]["required"])

    async def test_should_scaffold_a_real_python_project_via_mcp(self) -> None:
        """Read the generated files rather than counting a successful response alone."""
        result = json.loads(
            await self.adapter.handle_tool(
                {
                    "tool": "init_project",
                    "tool_arguments": {"name": "native_probe", "language": "python", "directory": str(self.project)},
                }
            )
        )
        assert not result.get("isError", False), result
        files = sorted(path for path in self.project.rglob("*") if path.is_file())  # noqa: ASYNC240 ~keep Inspect files after the completed MCP call.
        assert len(files) >= 3, files
        assert "pyproject.toml" in [path.name for path in files]
        assert all(path.stat().st_size > 0 for path in files), files


if __name__ == "__main__":
    unittest.main()
