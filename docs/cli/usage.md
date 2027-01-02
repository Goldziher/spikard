# CLI Usage

`spikard` is a codegen-first CLI with project scaffolding, validation, and an
MCP server.

## Install

```bash
brew install goldziher/tap/spikard
```

[Installation](../getting-started/installation.md#cli) lists the other ways.

## Top-Level Commands

```text
spikard init <name> --lang <language> [--dir <parent>] [--here] [--from <spec>]
spikard generate [<target> ...]
spikard validate <kind> <spec> [--lang <language>]
spikard tools export <spec>
spikard doctor [--dir <project>] [--lang <language>]
spikard features
spikard explain <code>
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

`init` also writes a [`spikard.toml`](#project-file), the example schema `api/openapi.yaml`, and an `AGENTS.md` and
`.mcp.json` for coding agents.

- `--here` creates the project in `--dir` itself, for example in a cloned repository, not in a new directory below it.
  Without `--dir` and `--root`, that is the working directory, also inside another Spikard project.
- `--from <spec>` uses your OpenAPI, AsyncAPI, OpenRPC, GraphQL or Protobuf schema instead of the example, and generates
  its code in the same run.
- `init` writes all files or none. An existing `README.md` or `.gitignore` stays as it is.

## Generate

Generate everything that the `spikard.toml` of the project lists:

```bash
spikard generate
```

Generate code from one contract or schema:

```bash
# OpenAPI
spikard generate openapi openapi.yaml --lang python --out ./src/api

# AsyncAPI
spikard generate asyncapi asyncapi.yaml --lang rust --out ./src/events

# JSON-RPC from OpenRPC
spikard generate jsonrpc rpc-spec.json --lang ruby --out ./lib/rpc

# GraphQL
spikard generate graphql schema.graphql --lang typescript --target all --out ./src

# Protobuf / gRPC
spikard generate protobuf user.proto --lang rust --out ./src

# Routes and an OpenAPI document from annotated SQL (preview)
spikard generate sql queries.sql --schema schema.sql --lang python
```

`generate openapi`, `generate asyncapi` and `generate jsonrpc` write a directory: the models, the routes and, except for
JSON-RPC, the tests, which later runs replace, and a file for your handlers, which they keep. See
[the layout of each language](../guides/code-generation.md#output-organization). `generate asyncapi` has no PHP and Elixir
output.

`generate graphql` and `generate protobuf` write one file.

`generate sql` is a preview. It writes `handlers.json`, `openapi.json` and `spikard-sql.json`, and no handlers. Pass
`openapi.json` to `spikard generate openapi` for handler skeletons. See [SQL-to-HTTP Codegen](../guides/sql-codegen.md).

Every target takes the same options:

| Option | Meaning |
|---|---|
| `--lang <language>`, `-l` | `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. Required unless `generate.lang` in `spikard.toml` names one. |
| `--out <directory>` | Directory to write to, created if missing. Default: `generate.out` in `spikard.toml`, else `generated`. |
| `--dry-run`, `--check`, `--diff`, `--force` | See [existing files](#existing-files). |

`--stdout` prints the code of `openapi`, `graphql` and `protobuf` as one text instead of writing it. The GraphQL
generator writes a second file with signatures for Ruby, so there it needs `--target resolvers`, `--target rbs` or a
directory. `--output` and `-o` are deprecated, see the
[migration note](../migration/v0.18-to-v0.19.md).

`generate openapi` prints a warning to stderr for each construct that the code does not carry. With `--strict`, it fails
instead. Generation runs no language toolchain.

### Project file

`spikard.toml` marks the project root and lists what `spikard generate` generates. Relative paths start at its directory.

```toml
[generate]
lang = "python"
out = "generated"

[[generate.openapi]]
schema = "api/openapi.yaml"
dto = "msgspec"

[[generate.protobuf]]
schema = "proto/users.proto"
include = ["proto"]
lang = "typescript"
out = "web/generated"
```

- `generate.lang` and `generate.out` are defaults for the targets and for the subcommands. An argument overrides them.
- `[[generate.<target>]]` adds a target: `openapi`, `asyncapi`, `jsonrpc`, `graphql`, `protobuf` or `sql`.
- Every key has the name of the command line option: `schema`, `lang`, `out`, `dto`, `target`, `include`, for `openapi`
  `strict`, and for `sql` `queries`, `schema` (a list), `dialect`, `decimal-mode`, `strict`, `no-openapi`, `api-title`
  and `api-version`.
- Two targets need different `out` directories if they write files of the same name, as `openapi`, `asyncapi` and
  `jsonrpc` do.
- An unknown key or invalid value stops the run with exit code 3. The error names the key and the line.

The [JSON schema of the file](schemas/spikard-toml.schema.json) gives editors completion and checks.

### Existing files

`init` and `generate` plan every file before the first write:

- A file that Spikard generated is replaced.
- A file that Spikard created for you to edit stays as it is, with a warning.
- Any other file is a conflict. The run stops with exit code 5 and writes nothing.

`--dry-run` prints the plan and writes nothing. `--force` replaces all of these files.

Every `generate` command also takes one of these options, which write nothing:

- `--check` exits with 4 and lists the stale files if a run would change a file.
- `--diff` prints what a run would change as a patch for `patch -p1` in the project root.

## Validation

`validate` checks whether code can be generated from a schema, and writes nothing:

```bash
spikard validate openapi openapi.yaml
spikard validate asyncapi chat.asyncapi.yaml --lang python
spikard validate openrpc openrpc.json
spikard validate graphql schema.graphql
spikard validate protobuf proto/users.proto --include proto
spikard validate sql sql/queries --schema sql/schema.sql --dialect postgresql
```

- Without `--lang`, it checks the generators of all languages. AsyncAPI has none for PHP and Elixir.
- An error means that no code can be generated; the exit code is 3. An invalid schema prints its diagnostics, also with
  `--format json`.
- A warning names a construct that the generated code leaves out; the exit code stays 0.
- Every diagnostic has a line and a column, or a JSON Pointer such as `/paths/~1users/get`.

`validate-asyncapi` is a deprecated spelling of `validate asyncapi` that the next minor release removes.

## Tools export

`tools export` prints the tools of an application as MCP tool definitions, so that you can review them in a pull
request or give them to a client before you deploy:

```bash
spikard tools export openapi.yaml > tools.json
```

The input is an OpenAPI 3.1 document in JSON or YAML. An operation is a tool if it has the extension
`x-spikard-tool`:

```yaml
paths:
  /notes/{id}:
    get:
      x-spikard-tool:
        name: get_note
        description: Read one note.
```

The extension takes `name` and `description`, and optionally `title`, `read_only`, `destructive`, `idempotent` and
`flatten_input`. Spikard does not write this extension into the OpenAPI document that a running application serves, so
add it to the document yourself.

The output is the document `{"tools": [...]}`, sorted by name, the same bytes on every run. `--format json` prints the
same document. The command writes no file; redirect the output.

- The input schema has the parameters and the JSON body of the operation. API key parameters of `securitySchemes`,
  cookies and the `Authorization` header are not arguments.
- The output schema is that of the first `2xx` response with JSON content.
- References have to name a schema in `components.schemas`, or a component of the same document for a parameter, a
  request body or a response. No other file or URL is read.
- The command cannot read the tool list from a running application yet: Spikard has no MCP endpoint for applications
  ([#361](https://github.com/Goldziher/spikard/issues/361)).
- The only format is that of MCP. Spikard has no export in the tool format of a model provider; that is tracked for
  after 1.0.0 in [#373](https://github.com/Goldziher/spikard/issues/373).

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
| 3 | Invalid input: a schema is missing, or a schema or `spikard.toml` is not valid |
| 4 | Stale output: `generate --check` found files that a run would change |
| 5 | Write conflict: files that Spikard did not generate would be overwritten |
| 6 | `doctor` found a failing check, or could run none |

`spikard explain write_conflict` prints what an error code means and how to fix it. With `--format json`, a failure has
its code in `error.code`; the [MCP page](../mcp.md#error-codes) lists them all.

Diagnostics go to stderr. `RUST_LOG` sets their level.

## Changes from 0.17

- Exit codes tell failures apart, as listed above.
- `--out` names a directory and replaces `--output`. `generate openapi`, `generate asyncapi` and `generate jsonrpc` write
  several files into it.
- Existing files that Spikard did not generate need `--force`.
- Paths outside the project root are refused. Pass a wider `--root` to reach them.
- `generate` no longer runs language toolchains. Run `spikard doctor` for the checks.
- `testing asyncapi` and `generate php-dto` are gone. They served the Spikard repository only.
- `mcp` needs a project root, and its HTTP transport needs a token.

## Runtime Note

The CLI does not currently provide a generic `run` or `serve` command for
applications. Start apps using the generated or binding-native entrypoints:

- Python: `uv run python -m my_api.app`
- TypeScript: `pnpm dev`
- Rust: `cargo run`
- Ruby: `bundle exec ruby bin/server`
- PHP: `php bin/server.php`
- Elixir: `mix run run.exs`
