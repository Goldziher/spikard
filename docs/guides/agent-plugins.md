# Coding agent plugins

The Spikard plugin gives a coding agent one skill and a connection to the local Spikard MCP server. The skill shows how to build and test a service in Python, TypeScript, Ruby and Rust, and how to generate code from an API schema. Its programs come from the [examples](https://github.com/Goldziher/spikard/tree/main/examples) in the repository, which have tests.

Install it in Claude Code, OpenCode, Pi and Hermes. The [sections below](#install) have the commands.

Only manifests, without an install command: Codex, Cursor, Gemini, Kimi, Factory, Copilot and Agent Plugins. See [Other clients](#other-clients).

## The Spikard CLI

The MCP server is part of the Spikard CLI. The plugin starts the first of these that works:

1. The `spikard` command on `PATH`.
2. `@spikard/cli` from npm, through `npx`, in the version of the plugin. This needs Node.js and no installation. The package is not published yet, so install the command until then.

If neither works, the launcher says so and lists the ways to [install the CLI](../getting-started/installation.md#cli), for example `brew install goldziher/tap/spikard`. The framework bindings do not contain it. The launcher is part of the MCP configuration, so it does not depend on the working directory of the client. It needs `sh` on `PATH`; on Windows, Git Bash and WSL have one.

Plugins use the stdio transport, and the server speaks MCP revision `2026-07-28` only, so the agent has to support that [protocol revision](../mcp.md#protocol-revision). The server needs a [project root](../mcp.md#project-root), so a client without MCP roots needs a `spikard.toml` in the project. No provider key is needed, and stdio needs no authentication. The server has thirteen tools; [MCP Server](../mcp.md#tool-reference) lists their parameters.

## Install

The npm package `@goldziher/opencode-spikard` and the PyPI package `spikard-hermes-plugin` are published separately from the other packages and can be older than this page. Their version is that of the CLI they were built for. For the current skill, use a checkout of the repository.

### Claude Code

```text
/plugin marketplace add Goldziher/spikard
/plugin install spikard@spikard
```

### OpenCode

Add the npm package to the `plugin` array of `opencode.json`:

```json
{ "plugin": ["@goldziher/opencode-spikard"] }
```

For a checkout, use the absolute path of `plugin/.opencode/plugins/spikard.js` instead. The plugin registers the skill as `spikard/spikard`.

### Pi

```bash
pi install npm:@goldziher/opencode-spikard
```

For a checkout, run `pi install /absolute/path/to/spikard/plugin`. Pi gets the skill only, because its packages cannot register an MCP server.

### Hermes

Copy the plugin from a checkout, then enable `spikard` in the plugin settings of Hermes:

```bash
mkdir -p "$HERMES_HOME/plugins"
cp -R plugin/.hermes/plugins/spikard "$HERMES_HOME/plugins/spikard"
```

The PyPI package `spikard-hermes-plugin` has the same files. The tool `spikard_call` takes a `tool` and optional `tool_arguments`, and `list_tools` returns the schemas of the server.

## What is tested

- CI loads the plugin of the repository with the plugin code of OpenCode, Pi and Hermes, and calls the MCP server through the Hermes plugin.
- The Claude Code commands were run by hand on a checkout with Claude Code 2.1.358. CI does not run them.
- The install commands for OpenCode, Pi and Hermes were not run in those clients.

## Other clients

The repository generates a manifest for each of these clients, but no test installs it. Use the installation of your client, and check that it lists `spikard` before you rely on it:

| Client | Manifest |
| --- | --- |
| Codex | `plugin/.codex-plugin/plugin.json` |
| Cursor | `plugin/.cursor-plugin/plugin.json` |
| Gemini | `plugin/gemini-extension.json` |
| Kimi | `plugin/kimi.plugin.json` |
| Factory | `plugin/.factory-plugin/plugin.json` |
| Copilot | `plugin/plugin.json` |
| Agent Plugins | `plugin/plugin.json` |

For a client without plugins, copy `skills/spikard` into the client's skills directory, retaining the entire `references/` folder. This provides instructions only; configure the local MCP server separately if the client supports it.

## Maintain and publish

Author product content in `plugin/.ai-rulez/`. Repository governance stays in `.ai-rulez/`. Both use a separate `config.plugins.toml` layer.

The programs of the skill come from the regions in `examples/`. After a change there, run `mise run docs:render`. The docs build rejects any other program in the skill. `crates/spikard-cli/tests/skill_reference.rs` runs every command of the skill, and compares its options, tools and error codes with the CLI.

Run `mise run plugin:generate`, `mise run ai:check`, and the public resource/native SDK tests before committing. Public `skills/` bytes are generated from the curated native bundle, with ownership hashes and drift checks.

The [publishing setup](https://github.com/Goldziher/spikard/blob/main/.github/PLUGIN-PUBLISHING.md) describes GitHub artifacts, npm and PyPI trusted publishers. Registry versions are immutable; a subsequent changed bundle needs a new version.
