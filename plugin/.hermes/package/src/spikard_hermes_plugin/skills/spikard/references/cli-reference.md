<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:26b9bc8db193db2015882ff5b123fc0a59aa2c740808c903f6f8bec7a632991a
Source-Hash: blake3:fbb4b566b7292cbd258e6bf82cc3e86cd278d1303c06c2005928a4fea76de1fc
Schema-Version: v1
-->

# Spikard CLI Reference

The paths below exist in a Spikard repository checkout. Elsewhere, use your own schema files.

```bash
spikard init my_service --lang python --dir .
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
spikard generate asyncapi testing_data/schemas/chat-service.asyncapi.yaml --lang typescript --output app.ts
spikard generate jsonrpc testing_data/schemas/user-api.openrpc.json --lang ruby --output handlers.rb
spikard generate protobuf testing_data/schemas/user-service.proto --lang php --output src/Proto.php
spikard generate php-dto --output src/Generated
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
spikard testing asyncapi test-app testing_data/schemas/chat-service.asyncapi.yaml --lang python --output app.py
spikard testing asyncapi all testing_data/schemas/chat-service.asyncapi.yaml --output generated_bundle
spikard validate-asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard features
```

`spikard generate graphql` and `spikard generate sql` have complete examples in [codegen-workflows.md](codegen-workflows.md).

## Output

| Command | Without `--output` |
| --- | --- |
| `generate openapi` | Prints the code to stdout |
| `generate jsonrpc` | Writes `handlers.<ext>` to the working directory |
| `generate graphql` | Writes `generated.<ext>` to the working directory |
| `generate sql` | Writes to `generated/` |
| `generate php-dto` | Writes to `src/Generated/` |
| `testing asyncapi fixtures` | Writes to `testing_data/` |
| `testing asyncapi all` | Writes below the working directory |
| `generate asyncapi`, `generate protobuf`, `testing asyncapi test-app` | Fails: `--output` is required |

## Options

- `--lang`: `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. `generate asyncapi`, `generate sql` and `testing asyncapi test-app` require it; elsewhere it defaults to `python`. `generate sql` accepts several values.
- `--dto`, on `generate openapi` and `generate asyncapi`: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP. Elixir has no option.
- `--target`: `all`, `types`, `resolvers` or `schema` for GraphQL; `all`, `messages` or `services` for Protobuf.
- `--include`, on `generate protobuf`: an import directory; repeat it for more.

## MCP server

`spikard mcp` serves over stdio. A build with the `mcp-http` Cargo feature also accepts `--transport http` with `--host` (default `127.0.0.1`) and `--port` (default `3001`).

Read [mcp-tools.md](mcp-tools.md) for the tools.
