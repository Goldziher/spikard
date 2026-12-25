# Spikard agent plugin

This plugin gives a coding agent the `spikard` skill, which shows how to build an HTTP service with Spikard, and a local connection to the Spikard MCP server, which scaffolds projects and generates code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL.

## Installation

In Claude Code:

```text
/plugin marketplace add Goldziher/spikard
/plugin install spikard@spikard
```

The guide linked below covers OpenCode, Pi and Hermes, and lists the clients that have only a manifest.

## Requirement

The plugin does not contain the server. It starts the `spikard` command on `PATH`. If there is none, it runs the npm package `@spikard/cli` through `npx`, which needs Node.js. That package is not published yet, so install the command:

```bash
brew install goldziher/tap/spikard
```

`cargo binstall spikard-cli` and the archives of the [releases](https://github.com/Goldziher/spikard/releases) have the same command.

The Pi package contains the skill only, without the MCP connection.

## More information

- [Installation for each client](https://github.com/Goldziher/spikard/blob/main/docs/guides/agent-plugins.md)
- [Source of the plugin](https://github.com/Goldziher/spikard/tree/main/plugin/.ai-rulez)
