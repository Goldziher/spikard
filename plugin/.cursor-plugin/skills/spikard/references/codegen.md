<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:a4e0856514919101058cad1b4317056d2b493a830383d5405959ad6dbdbcf62e
Source-Hash: blake3:39638d307a152310e1390245bff78cd3da23b2dcc381f8fbd37f0560cd5862be
Schema-Version: v1
-->

# Scaffold and generate

The command `spikard` creates projects and writes code from API schemas. The language packages do not contain it:

```bash
cargo install spikard-cli --locked
```

`brew install goldziher/tap/spikard` and `cargo binstall spikard-cli` install the same command. If `spikard doctor --help` fails, the installed version is older than this skill: follow the `--help` of that version.

## State of the generated code

The generators write models and handler stubs. For every language except Rust, treat a generated application and the registration of its routes as code that does not run with the current packages. The known causes:

- `spikard init`: the applications for Python, TypeScript, PHP and Elixir import names that the packages do not export. The route `/echo` of the Ruby application always fails.
- OpenAPI: the handlers for Python, TypeScript and Elixir import such names too. The output for Ruby is a Sinatra application and does not use the `spikard` gem.
- AsyncAPI: so do the handlers for every language except Rust.
- OpenRPC: so does the example block at the end of the Python file. The output for Ruby uses WEBrick, not the `spikard` gem.
- Elixir: the output for GraphQL and Protobuf uses modules that the package does not have.

A command that succeeds and a schema that is valid do not prove that the code runs. Work like this:

1. Generate, and keep the models.
2. Write the application and the handlers yourself, as in the reference of the language.
3. Keep your code in other files than the generated ones. The next run replaces those, except the handler skeletons for AsyncAPI and OpenRPC, which only `--force` replaces.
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

OpenAPI 3.0, for models and handlers of a REST API:

```bash
spikard generate openapi api/openapi.yaml --lang python --dto msgspec --output generated.py --dry-run
spikard generate openapi api/openapi.yaml --lang python --dto msgspec --output generated.py
```

AsyncAPI 3.0, for WebSocket channels and server-sent events:

```bash
spikard validate-asyncapi api/asyncapi.yaml
spikard generate asyncapi api/asyncapi.yaml --lang typescript --output events.ts
```

OpenRPC, for JSON-RPC 2.0:

```bash
spikard generate jsonrpc api/openrpc.json --lang ruby --output handlers.rb
```

Protobuf, for messages and gRPC services:

```bash
spikard generate protobuf proto/user.proto --lang python --include proto --output user.py
```

GraphQL, from SDL or introspection JSON:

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

This output has no handler. You write the handler and the database access.

The remaining commands write test data and test applications for an AsyncAPI document, and the PHP classes `Request` and `Response`:

```bash
spikard testing asyncapi fixtures api/asyncapi.yaml --output generated_fixtures
spikard testing asyncapi test-app api/asyncapi.yaml --lang python --output test_app.py
spikard testing asyncapi all api/asyncapi.yaml --output generated_bundle
spikard generate php-dto --output src/Generated
```

## Without an output path

| Command | Result |
| --- | --- |
| `generate openapi` | Prints the code |
| `generate jsonrpc` | Writes `handlers.<ext>` to the project root |
| `generate graphql` | Writes `generated.<ext>` to the project root |
| `generate sql` | Writes to `generated/` |
| `generate php-dto` | Writes to `src/Generated/` |
| `testing asyncapi fixtures` | Writes to `testing_data/` |
| `testing asyncapi all` | Writes to the project root |
| `generate asyncapi`, `generate protobuf`, `testing asyncapi test-app` | Fails: `--output` is required |

## Options

| Option | Meaning |
| --- | --- |
| `--lang` | `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. Required for AsyncAPI and SQL, else `python` by default. SQL takes several values |
| `--output` | File to write. For SQL, PHP classes, fixtures and `testing asyncapi all`, a directory |
| `--dry-run` | Print the plan for every file and write nothing |
| `--force` | Replace files that Spikard did not generate, and the handler skeletons that you may have edited |
| `--dto` | OpenAPI and AsyncAPI: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP |
| `--target` | GraphQL: `all`, `types`, `resolvers`, `schema`, or `rbs` for Ruby. Protobuf: `all`, `messages` or `services` |
| `--include` | Protobuf: a directory for imports. Repeat it for more |
| `--schema` | SQL: a file or directory with the table definitions. Required, repeat it for more |
| `--dialect` | SQL: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake` |
| `--decimal-mode` | SQL: `string-pattern` keeps the precision of a decimal, `number` does not |
| `--strict` | SQL: reject a column type that would become any JSON |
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
    "location": { "path": "generated.py", "line": null, "column": null },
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
| 5 | `write_conflict` |

`spikard doctor` exits with 6 when a check failed or none could run.

On a `write_conflict`, nothing was written. Pass `--force` only if the user agrees to lose the files.
