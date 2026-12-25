# CLI Usage

`spikard` is a codegen-first CLI with project scaffolding, AsyncAPI testing
helpers, validation, and an MCP server.

## Install

```bash
cargo install {{ package.cli }}
```

## Top-Level Commands

```text
spikard init <name> --lang <language> [--dir <parent>]
spikard generate <target> ...
spikard testing asyncapi <target> ...
spikard validate-asyncapi <schema>
spikard doctor [--dir <project>] [--lang <language>]
spikard features
spikard mcp
```

Every command takes two global options:

| Option | Meaning |
|---|---|
| `--format text` or `--format json` | Print text for people (default), or the JSON document that the MCP tool returns. A failure is a JSON document too. |
| `--root <directory>` | Project root. Relative paths start here and paths outside are refused. Default: the closest directory with a `spikard.toml`, else the working directory. |

## Init

Create a starter project for a supported binding:

```bash
spikard init my_api --lang python --dir .
```

Supported languages: `python`, `typescript`, `rust`, `ruby`, `php`, `elixir`

!!! warning "Most starter projects do not run"
    The Python, TypeScript, PHP and Elixir starters use names that the published packages do not export, such as
    `Spikard` in Python. The Ruby starter runs, but its `/echo` route always answers with an error, because the handler
    receives no request object. Start from the [quick start](../getting-started/quickstart.md) instead. Some
    [generated handlers](../guides/code-generation.md#generated-code-that-does-not-run) have the same problem.

## Generate

Generate code from a contract or schema:

```bash
# OpenAPI
spikard generate openapi openapi.yaml --lang python --output ./src/api

# AsyncAPI
spikard generate asyncapi asyncapi.yaml --lang rust --output ./src/events

# JSON-RPC from OpenRPC
spikard generate jsonrpc rpc-spec.json --lang ruby --output ./lib/rpc

# GraphQL
spikard generate graphql schema.graphql --lang typescript --target all --output ./src/generated.ts

# Protobuf / gRPC
spikard generate protobuf user.proto --lang rust --output ./src/generated.rs

# PHP DTO helpers
spikard generate php-dto --output ./src/Generated

# Routes and an OpenAPI document from annotated SQL (preview)
spikard generate sql queries.sql --schema schema.sql --lang python
```

`generate openapi`, `generate asyncapi` and `generate jsonrpc` write a directory: the models, the routes
and, except for JSON-RPC, the tests, which later runs replace, and a file for your handlers, which they keep. See [the layout of each language](../guides/code-generation.md#output-organization).

`generate sql` is a preview. It writes `handlers.json`, `openapi.json` and `spikard-sql.json` to `generated/`,
and no handlers. Pass `openapi.json` to `spikard generate openapi` for handler skeletons. See
[SQL-to-HTTP Codegen](../guides/sql-codegen.md).

Generation runs no language toolchain. Without `--output`, `generate openapi` prints the code to stdout and its
warnings to stderr. The guide lists [what the other commands do](../guides/code-generation.md#other-protocols).

### Existing files

`init`, `generate` and `testing` plan every file before the first write:

- A file that Spikard generated is replaced.
- A file that Spikard created for you to edit stays as it is, with a warning.
- Any other file is a conflict. The run stops with exit code 5 and writes nothing.

`--dry-run` prints the plan and writes nothing. `--force` replaces all of these files.

Every `generate` and `testing asyncapi` command also takes one of these options, which write nothing:

- `--check` exits with 4 and lists the stale files if a run would change a file.
- `--diff` prints what a run would change as a patch for `patch -p1` in the project root.

## AsyncAPI Testing Helpers

```bash
spikard testing asyncapi fixtures chat.asyncapi.yaml --output ./testing_data
```

## Validation

```bash
spikard validate-asyncapi chat.asyncapi.yaml
spikard features
```

## Doctor

`doctor` finds the language tools of a project and runs its type checks, linters and builds. It is the only
command that runs language toolchains. It prefers the tools of the project (`node_modules/.bin`,
`vendor/bin`, `.venv`) to those on `PATH`.

```bash
spikard doctor --dir ./my_api
spikard doctor --lang python --format json
```

## MCP

Start the MCP server over stdio:

```bash
spikard mcp --root ./my_api
```

With HTTP transport, at `http://127.0.0.1:3001/mcp`:

```bash
export SPIKARD_MCP_TOKEN="$(openssl rand -hex 32)"
spikard mcp --transport http --port 3001 --root ./my_api
```

Every HTTP request needs `Authorization: Bearer <token>`. Without `SPIKARD_MCP_TOKEN`, the server generates a
token for the run and prints it to stderr. `mcp` does not fall back to the working directory as its project
root. See [MCP Server](../mcp.md) for the root, the token and `--allow-non-loopback`.

## Exit Codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Internal error, such as a failed write |
| 2 | Usage error, or a path outside the project root |
| 3 | Invalid input: a schema is missing or not valid |
| 4 | Stale output: `generate --check` found files that a run would change |
| 5 | Write conflict: files that Spikard did not generate would be overwritten |
| 6 | `doctor` found a failing check, or could run none |

Diagnostics go to stderr. `RUST_LOG` sets their level.

## Changes from 0.17

- Exit codes tell failures apart, as listed above.
- `--output` of `generate openapi` and `generate asyncapi` is a directory, no longer a file.
- Existing files that Spikard did not generate need `--force`.
- Paths outside the project root are refused. Pass a wider `--root` to reach them.
- `generate` no longer runs language toolchains. Run `spikard doctor` for the checks.
- `mcp` needs a project root, and its HTTP transport needs a token.

## Runtime Note

The CLI does not currently provide a generic `run` or `serve` command for
applications. Start apps using the generated or binding-native entrypoints:

- Python: `uv run python -m my_api.app`
- TypeScript: `pnpm dev`
- Rust: `cargo run`
- Ruby: `bundle exec ruby bin/server`
- PHP: `php bin/server.php`
- Elixir: `mix run --no-halt run.exs`
