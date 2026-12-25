# Coding agent plugins

The Spikard plugin gives a coding agent the public skill `spikard`, which shows how to build a service in Python, TypeScript, Ruby and Rust, and a connection to the Spikard MCP server.

## The Spikard CLI

The MCP server is part of the Spikard CLI. The plugin starts the first of these that works:

1. The `spikard` command on `PATH`.
2. `@spikard/cli` from npm, through `npx`, in the version of the plugin. This needs Node.js and no installation. The package is not published yet, so install the command until then.

If neither works, the launcher says so and lists the ways to [install the CLI](../getting-started/installation.md#cli), for example `brew install goldziher/tap/spikard`. The framework bindings do not contain it. The launcher is part of the MCP configuration, so it does not depend on the working directory of the client. It needs `sh` on `PATH`; on Windows, Git Bash and WSL have one.

Plugins use the stdio transport. The server needs a [project root](../mcp.md#project-root), so a client without MCP roots needs a `spikard.toml` in the project. The server has twelve tools, including SQL-to-HTTP generation. Inspect `list_tools` request schemas before supplying arguments. No provider key is needed, and stdio needs no authentication.

## Install

You can install the plugin in these clients.

| Client | Source | What was tested |
| --- | --- | --- |
| Claude Code | This repository as a marketplace | The install command, with a local copy of the marketplace |
| OpenCode | Checkout, or `@goldziher/opencode-spikard` on npm | CI registers the skill and the MCP server with the OpenCode SDK, from the checkout |
| Hermes | Checkout, or `spikard-hermes-plugin` on PyPI | CI installs the directory of the checkout and finds the skill and the tool |

Both registry packages have version 0.17.2, which is older than this page and does not have the skill and the launcher that it describes.

Claude Code:

```text
/plugin marketplace add Goldziher/spikard
/plugin install spikard@spikard
```

OpenCode: add the absolute path of `plugin/.opencode/plugins/spikard.js` in a checkout to the `plugin` array of `opencode.json`. The skill has the name `spikard/spikard`.

Hermes: copy `plugin/.hermes/plugins/spikard` to `$HERMES_HOME/plugins/spikard` and enable `spikard` in the plugin settings. The tool `spikard_call` takes `tool` and `tool_arguments`; its tool `list_tools` returns the schemas of the server.

## Other clients

The repository also has generated manifests for Codex, Cursor, Gemini, Kimi, Pi, Factory, Copilot and Agent Plugins 1.0, in `plugin/`. No installation of them is tested, so this page gives no command. For such a client:

1. Copy the directory `skills/spikard`, with its `references/`, to the skills directory of the client.
2. If the client supports MCP, add the [server](../mcp.md) to its configuration. Pi has the skill only.

## Maintain and publish

Author product content in `plugin/.ai-rulez/`; repository governance stays in `.ai-rulez/`. Both use a separate `config.plugins.toml` layer. The programs of the skill come from `examples/`. Run `mise run plugin:generate`, `mise run ai:check`, and the public resource/native SDK tests before committing. Public `skills/` bytes are generated from the curated native bundle, with ownership hashes and drift checks.

The [publishing setup](https://github.com/Goldziher/spikard/blob/main/.github/PLUGIN-PUBLISHING.md) describes GitHub artifacts, npm and PyPI trusted publishers. Registry versions are immutable; a subsequent changed bundle needs a new version.
