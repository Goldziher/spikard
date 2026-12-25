# Spikard agent plugin

This plugin gives a coding agent the `spikard` skill and a local connection to the Spikard MCP server, which scaffolds projects and generates code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL.

## Requirement

The plugin does not contain the server. It starts the `spikard` command on `PATH`. If there is none, it runs the npm package `@spikard/cli` through `npx`, which needs Node.js. To install the command, use one of these; none needs Rust:

```bash
npm install -g @spikard/cli
brew install goldziher/tap/spikard
```

The Pi package contains the skill only, without the MCP connection.

## More information

- [Installation for each client](https://github.com/Goldziher/spikard/blob/main/docs/guides/agent-plugins.md)
- [Source of the plugin](https://github.com/Goldziher/spikard/tree/main/plugin/.ai-rulez)
