# Spikard CLI Reference

The paths below exist in a Spikard repository checkout. Elsewhere, use your own schema files.

```bash
spikard init my_service --lang python --dir .
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
spikard generate asyncapi testing_data/schemas/chat-service.asyncapi.yaml --lang rust --output src/chat
spikard generate jsonrpc testing_data/schemas/user-api.openrpc.json --lang ruby --output handlers.rb
spikard generate protobuf testing_data/schemas/user-service.proto --lang php --output src/Proto.php
spikard generate php-dto --output src/Generated
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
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
| `generate asyncapi`, `generate protobuf` | Fails: `--output` is required |

## Options

- `--output`, on `generate openapi` and `generate asyncapi`: a directory. On `generate jsonrpc`, `graphql` and `protobuf`: a file.
- `--check`, on `generate` and `testing asyncapi` commands: write nothing and exit with 4 if a run would change a file.
- `--diff`, on the same commands: write nothing and print the changes for `patch -p1`.
- `--lang`: `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. `generate asyncapi` and `generate sql` require it; elsewhere it defaults to `python`. `generate asyncapi` has no PHP or Elixir output. `generate sql` accepts several values.
- `--dto`, on `generate openapi` and `generate asyncapi`: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP. Elixir has no option.
- `--target`: `all`, `types`, `resolvers` or `schema` for GraphQL; `all`, `messages` or `services` for Protobuf.
- `--include`, on `generate protobuf`: an import directory; repeat it for more.

## MCP server

`spikard mcp` serves over stdio. A build with the `mcp-http` Cargo feature also accepts `--transport http` with `--host` (default `127.0.0.1`) and `--port` (default `3001`).

Read [mcp-tools.md](mcp-tools.md) for the tools.
