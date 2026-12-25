# Spikard agent plugin

This plugin gives a coding agent the `spikard` skill and a local connection to the Spikard MCP server, which scaffolds projects and generates code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL.

## Requirement

The plugin does not contain the server. Install the `spikard` command first and make sure it is on `PATH`:

```bash
cargo install spikard-cli --locked
```

The Pi package contains the skill only, without the MCP connection.

## More information

- [Installation for each client](https://github.com/Goldziher/spikard/blob/main/docs/guides/agent-plugins.md)
- [Source of the plugin](https://github.com/Goldziher/spikard/tree/main/plugin/.ai-rulez)
