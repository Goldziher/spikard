# AI-RULEZ :: GENERATED FILE — DO NOT EDIT
# Content-Hash: blake3:5c63e7383b332e857c1c15163993668ab238a6f1c546ae52356f726974526d69
# Source-Hash: blake3:27ec75d1a0cfde94f627b2671f2444528149bad846ceaacf887d65f0b36d822a
# Schema-Version: v1

"""Register product skills and a local MCP tool bridge with Hermes."""

from __future__ import annotations

import asyncio
import json
import os
import shutil
from pathlib import Path
from typing import TYPE_CHECKING

import yaml
from mcp import Client, MCPError, StdioServerParameters

if TYPE_CHECKING:
    from hermes_cli.plugins import PluginContext

PLUGIN_NAME = "spikard"
CLI_COMMAND = "spikard"
# scripts/sync_plugin_version.py keeps this at the version of the plugin.
CLI_PACKAGE = "@spikard/cli@0.18.0"
SERVER_ARGUMENTS = ["mcp"]
TOOL_NAMES = [
    "init_project",
    "generate_project",
    "generate_openapi",
    "generate_asyncapi_handlers",
    "generate_jsonrpc",
    "generate_graphql",
    "generate_protobuf",
    "generate_sql",
    "validate",
    "export_tools",
    "doctor",
    "get_features",
    "explain_error",
]
DISCOVERY_TOOL = "list_tools"
REQUEST_TIMEOUT_SECONDS = 300


def error_details(error: BaseException) -> str:
    """Expose SDK task-group causes instead of hiding the actionable failure."""
    if isinstance(error, ExceptionGroup):
        return "; ".join(error_details(cause) for cause in error.exceptions)[:1024]
    return str(error)[:1024]


def cli_command() -> list[str] | None:
    """Find the CLI on PATH, else run its npm package."""
    if command := shutil.which(CLI_COMMAND):
        return [command]
    if npx := shutil.which("npx"):
        return [npx, "--yes", f"--package={CLI_PACKAGE}", "--", CLI_COMMAND]
    return None


async def call_tool(arguments: dict[str, object], **_kwargs: object) -> dict[str, object]:
    """Call one supported MCP tool using the installed local CLI."""
    if not isinstance(arguments, dict) or set(arguments) - {"tool", "tool_arguments"}:
        return {"error": "Pass an object containing tool and optional tool_arguments."}
    tool = arguments.get("tool")
    parameters = arguments.get("tool_arguments", {})
    if tool not in [*TOOL_NAMES, DISCOVERY_TOOL] or not isinstance(parameters, dict):
        return {"error": "Choose a supported tool and provide an object of tool_arguments."}
    command = cli_command()
    if command is None:
        return {
            "error": "Install the Spikard CLI: brew install goldziher/tap/spikard, or cargo binstall spikard-cli. "
            "The plugin README lists other ways."
        }

    server = StdioServerParameters(command=command[0], args=[*command[1:], *SERVER_ARGUMENTS], env=os.environ.copy())
    try:
        async with asyncio.timeout(REQUEST_TIMEOUT_SECONDS):
            # The client probes with server/discover. A CLI without it, up to 0.18, gets the initialize handshake.
            async with Client(server, read_timeout_seconds=REQUEST_TIMEOUT_SECONDS) as client:
                if tool == DISCOVERY_TOOL:
                    result = await client.list_tools()
                else:
                    result = await client.call_tool(tool, parameters)
                # The wire names, such as inputSchema and isError, are the contract of this tool.
                return result.model_dump(mode="json", by_alias=True, exclude_none=True)
    except TimeoutError:
        return {"error": f"{CLI_COMMAND} MCP request timed out; prepare models or reduce the workload."}
    except (MCPError, OSError, ExceptionGroup, ValueError) as error:
        return {"error": f"{CLI_COMMAND} MCP request failed: {error_details(error)}"}


async def handle_tool(arguments: dict[str, object], **kwargs: object) -> str:
    """Return the native text contract while preserving structured MCP fields as JSON."""
    return json.dumps(await call_tool(arguments, **kwargs), ensure_ascii=False)


def register(ctx: PluginContext) -> None:
    """Register every bundled skill and one tool spanning the native MCP surface."""
    for path in sorted((Path(__file__).parent / "skills").glob("*/SKILL.md")):
        frontmatter = path.read_text(encoding="utf-8").split("---", 2)[1]
        metadata = yaml.safe_load(frontmatter)
        ctx.register_skill(metadata["name"], path, description=metadata["description"])
    name = PLUGIN_NAME.replace("-", "_") + "_call"
    description = f"Call a {PLUGIN_NAME} tool on the local MCP server. Select list_tools to inspect request schemas; use namespaced skills for workflows."
    schema = {
        "name": name,
        "description": description,
        "parameters": {
            "type": "object",
            "properties": {
                "tool": {"type": "string", "enum": [*TOOL_NAMES, DISCOVERY_TOOL]},
                "tool_arguments": {"type": "object", "description": "Arguments accepted by the selected MCP tool."},
            },
            "required": ["tool"],
            "additionalProperties": False,
        },
    }
    ctx.register_tool(name=name, toolset=PLUGIN_NAME, schema=schema, handler=handle_tool, is_async=True)
