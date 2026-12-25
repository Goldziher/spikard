# Spikard CLI Reference

The paths below exist in a Spikard repository checkout. Elsewhere, use your own schema files.

```bash
spikard init my_service --lang python --dir .
spikard generate openapi testing_data/schemas/todo-api.openapi.yaml --lang python
spikard generate asyncapi testing_data/schemas/chat-service.asyncapi.yaml --lang rust --out src/chat
spikard generate jsonrpc testing_data/schemas/user-api.openrpc.json --lang ruby --out lib/rpc
spikard generate protobuf testing_data/schemas/user-service.proto --lang php --out src
spikard validate asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard features
spikard explain write_conflict
```

`spikard generate graphql` and `spikard generate sql` have complete examples in [codegen-workflows.md](codegen-workflows.md).

## Output

`--out` names a directory. Without it, `generate` commands write to `generate.out` of `spikard.toml`, else to `generated/`. The CLI names the files. `generate openapi`, `asyncapi` and `jsonrpc` write models, routes and a file for your handlers; `graphql` and `protobuf` write one file, such as `graphql_schema.py`. `--stdout`, on `openapi`, `graphql` and `protobuf`, prints the code instead. `--output` and `-o` are deprecated.

`spikard generate` without a subcommand generates everything that `spikard.toml` lists:

```toml
[generate]
lang = "python"

[[generate.openapi]]
schema = "api/openapi.yaml"
```

## Options

- `--lang`: `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. Required unless `generate.lang` in `spikard.toml` names one. `generate asyncapi` has no PHP or Elixir output.
- `--check`, on every `generate` command: write nothing and exit with 4 if a run would change a file.
- `--diff`, on the same commands: write nothing and print the changes for `patch -p1`.
- `--strict`, on `generate openapi`: fail if the code does not carry a construct of the schema, instead of warning.
- `--dto`, on `generate openapi` and `generate asyncapi`: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP. Elixir has no option.
- `--target`: `all`, `types`, `resolvers` or `schema` for GraphQL; `all`, `messages` or `services` for Protobuf.
- `--include`, on `generate protobuf` and `validate protobuf`: an import directory; repeat it for more.
- `init --here` creates the project in `--dir` itself, by default the working directory; `init --from <spec>` starts from your schema and generates its code.

## Validation

`spikard validate <kind> <spec>` takes `openapi`, `asyncapi`, `openrpc`, `graphql`, `protobuf` or `sql`, and writes nothing. `sql` also needs `--schema`. Without `--lang` it checks the generators of every language. An invalid schema exits with code 3; `--format json` prints the diagnostics.

## MCP server

`spikard mcp` serves over stdio. It also accepts `--transport http` with `--host` (default `127.0.0.1`) and `--port` (default `3001`).

Read [mcp-tools.md](mcp-tools.md) for the tools.
