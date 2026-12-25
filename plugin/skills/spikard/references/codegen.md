<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:08b250340fa93229d936c55d97e037522cf4df4dfb1080a834cbce34ac1e0044
Source-Hash: blake3:f93524fe6066b58d79ee97f45b8cb78d511e6f1f2e867b000f6a43620c5da20d
Schema-Version: v1
-->

# Scaffold and generate

The command `spikard` creates projects and writes code from API schemas. The language packages do not contain it:

```bash
cargo install spikard-cli --locked
```

`brew install goldziher/tap/spikard` and `cargo binstall spikard-cli` install the same command. If `spikard generate openapi --help` does not list `--check`, the installed version is older than this skill: follow the `--help` of that version.

## State of the generated code

A command that succeeds does not prove that the code runs: generation does not load the packages. Some output uses names that the packages do not have, or needs more work:

| Output | State |
| --- | --- |
| `spikard init` | The projects for Python, TypeScript, PHP and Elixir do not run. The one for Ruby runs, except its route `/echo` |
| OpenAPI | Runs for Python, TypeScript, Ruby and Rust, but the TypeScript code does not pass `tsc`. The Elixir code uses a module that the package does not have |
| AsyncAPI | Runs for Rust only. The packages for Python, TypeScript and Ruby have no WebSocket or SSE routes |
| OpenRPC | An application for Python, TypeScript, Ruby and Rust. PHP and Elixir get a dispatcher that you call from your own route |
| GraphQL | Types, resolver stubs and a schema. The Python package has no API that serves them. The Elixir code uses a module that the package does not have. For Python and TypeScript, the targets `all` and `schema` fail at import if the schema uses `DateTime`, `Date`, `Time`, `JSON` or `Upload` |
| Protobuf | Types and stubs, without a server and without the binary format. The Elixir code uses a module that the package does not have |
| SQL | JSON files, no code |

The PHP and Elixir generators, and those for GraphQL, Protobuf and SQL, are previews.

1. Start a new project from the reference of the language, not from `spikard init`.
2. Generate into a directory of its own.
3. Where the output does not run, keep the models and write the handlers yourself, as the reference of the language shows.
4. Start the application and send a request.

## Create a project

```bash
spikard init my_service --lang python --dry-run
spikard init my_service --lang python
```

- The project directory is `my_service` in `--dir`, by default the project root.
- The languages are `python`, `typescript`, `rust`, `ruby`, `php` and `elixir`.
- Each language has its own rules for names. `my-service` is not valid for Python.

## Generate

For OpenAPI, AsyncAPI and OpenRPC, `--output` names a directory. Edit only the handler file in it: `handlers.*`, or `Handlers.php`. Later runs keep that file and replace the others.

OpenAPI 3.0 or 3.1, for the models, the routes and the handlers of a REST API. Python, TypeScript, Ruby and Rust also get a typed client and one test for each operation:

```bash
spikard generate openapi api/openapi.yaml --lang python --dto msgspec --output src/api --dry-run
spikard generate openapi api/openapi.yaml --lang python --dto msgspec --output src/api
```

A generated test fails until you write its handler. After a change to the document, generate again and add the missing handlers. The type checker, or for Rust the compiler, names them. In Ruby, the application stops at the start with an `ArgumentError`. Read the warnings of the command: they name what the code does not carry.

The routes of these four languages check the `security` of the document. PHP and Elixir code checks no credentials. The handler file reads the secrets from the environment, and has functions for the schemes that Spikard cannot check. Those functions answer 401 until you write them.

In CI, compare the files with the document. This exits with 4 if a run would change a file:

```bash
spikard generate openapi api/openapi.yaml --lang ruby --output lib/api
spikard generate openapi api/openapi.yaml --lang ruby --output lib/api --check
```

AsyncAPI 3.0, for WebSocket channels and server-sent events, with a test of every channel. There is no output for PHP and Elixir:

```bash
spikard validate-asyncapi api/asyncapi.yaml
spikard generate asyncapi api/asyncapi.yaml --lang rust --output src/events
```

OpenRPC 1.3, for JSON-RPC 2.0. The code has models, a dispatcher and handlers, without tests:

```bash
spikard generate jsonrpc api/openrpc.json --lang ruby --output lib/rpc
```

Protobuf, for messages and gRPC services, in one file:

```bash
spikard generate protobuf proto/user.proto --lang python --include proto --output user.py
```

GraphQL, from SDL or introspection JSON, in one file:

```bash
cat > blog.graphql <<'EOF'
type Post {
  id: ID!
  title: String!
}

type Query {
  post(id: ID!): Post
}
EOF
spikard generate graphql blog.graphql --lang rust --target types --output blog.rs
```

SQL, for route metadata and an OpenAPI 3.1 document. Name each query and give it a route:

```bash
mkdir -p queries
cat > schema.sql <<'EOF'
CREATE TABLE users (id INTEGER PRIMARY KEY, email TEXT NOT NULL);
EOF
cat > queries/users.sql <<'EOF'
-- @name GetUser
-- @returns :one
-- @http GET /users/{id}
SELECT id, email FROM users WHERE id = $1;
EOF
spikard generate sql queries --schema schema.sql --lang python
```

This writes `handlers.json`, `openapi.json` and `spikard-sql.json`, and no handler. Pass `openapi.json` to `spikard generate openapi` for handlers. You write the database access.

The remaining commands write test data for an AsyncAPI document, and the PHP classes `Request` and `Response`:

```bash
spikard testing asyncapi fixtures api/asyncapi.yaml --output generated_fixtures
spikard generate php-dto --output src/Generated
```

## Without an output path

| Command | Result |
| --- | --- |
| `generate openapi` | Prints a sketch of the code |
| `generate jsonrpc` | Writes to `rpc/` |
| `generate graphql` | Writes `generated.<ext>` to the project root |
| `generate sql` | Writes to `generated/` |
| `generate php-dto` | Writes to `src/Generated/` |
| `testing asyncapi fixtures` | Writes to `testing_data/` |
| `generate asyncapi`, `generate protobuf` | Fails: `--output` is required |

## Options

| Option | Meaning |
| --- | --- |
| `--lang` | `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. Required for AsyncAPI and SQL, else `python` by default. AsyncAPI has no PHP and Elixir. SQL takes several values |
| `--output` | Directory to write to. For GraphQL and Protobuf, a file |
| `--dry-run` | Print the plan for every file and write nothing |
| `--check` | Write nothing, and exit with 4 if a run would change a file. Not for `init`. For OpenAPI, it needs `--output` |
| `--diff` | Write nothing, and print the changes for `patch -p1`. Not for `init`, and not together with `--check`. For OpenAPI, it needs `--output` |
| `--force` | Replace files that Spikard did not generate, and the handler skeletons that you may have edited |
| `--dto` | OpenAPI and AsyncAPI: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP. A `dataclass` does not enforce limits such as a minimum length, `msgspec` does |
| `--target` | GraphQL: `all`, `types`, `resolvers`, `schema`, or `rbs` for Ruby. Protobuf: `all`, `messages` or `services` |
| `--include` | Protobuf: a directory for imports. Repeat it for more |
| `--schema` | SQL: a file or directory with the table definitions. Required, repeat it for more |
| `--dialect` | SQL: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake` |
| `--decimal-mode` | SQL: `string-pattern` keeps the precision of a decimal, `number` does not |
| `--strict` | OpenAPI: fail if the code does not carry a part of the document. SQL: reject a column type that would become any JSON |
| `--root` | Project root: relative paths start in it and no path leaves it. The default is the closest directory with a `spikard.toml`, else the working directory |
| `--format` | `text` or `json` |

Generation runs no compiler and no formatter. `spikard doctor` finds the language tools of a project and runs its type checks, linters and builds.

`spikard features` lists the languages, the packages and what is generated for each.

## Errors

With `--format json`, a failed command prints one document. A failed MCP call returns the same:

```json
{
  "error": {
    "code": "write_conflict",
    "message": "...",
    "causes": [],
    "location": { "path": "lib/api/routes.rb", "line": null, "column": null },
    "hint": "..."
  }
}
```

Branch on `code`, not on `message`, and follow `hint` if there is one.

| Exit code | Codes |
| --- | --- |
| 1 | `internal_error` |
| 2 | `usage_error`, `path_outside_root`, `path_unresolvable`, `no_project_root` |
| 3 | `input_not_found`, `invalid_input` |
| 4 | `stale_output` |
| 5 | `write_conflict` |

`spikard doctor` exits with 6 when a check failed or none could run.

On a `write_conflict`, nothing was written. Pass `--force` only if the user agrees to lose the files.
