# Scaffold and generate

The command `spikard` creates projects and writes code from API schemas. The language packages do not contain it:

```bash
brew install goldziher/tap/spikard
```

`cargo binstall spikard-cli` installs the same command, and so does `npm install -g @spikard/cli` from the first release that publishes this npm package. If `spikard explain --help` fails, the installed version is older than this skill: follow the `--help` of that version.

## State of the generated code

The generators write models and handler stubs. For every language except Rust, treat a generated application and the registration of its routes as code that does not run with the current packages. The known causes:

- `spikard init`: the applications for Python, TypeScript, PHP and Elixir import names that the packages do not export.
- OpenAPI: the same is true of the handlers for Python, TypeScript and Elixir. The output for Ruby is a Sinatra application and does not use the `spikard` gem.
- AsyncAPI: the same is true of the handlers for every language except Rust.
- OpenRPC: the start-up block at the end of the Python file imports `Spikard`, which does not exist. The output for Ruby uses WEBrick, not the `spikard` gem.
- Elixir: most of the output uses modules that the package does not have.

A command that succeeds and a schema that is valid do not prove that the code runs. Work like this:

1. Generate, and keep the models.
2. Write the application and the handlers yourself, as in the reference of the language.
3. Keep your code in other files than the generated ones. The next run replaces those, except the handler skeletons for AsyncAPI and OpenRPC, which only `--force` replaces.
4. Start the application and send a request.

## Create a project

```bash
spikard init my_service --lang python --from api/openapi.yaml
```

- The project directory is `my_service` in `--dir`, by default the working directory. `--here` creates the project in `--dir` itself.
- `--from` takes an OpenAPI, AsyncAPI, OpenRPC, GraphQL or Protobuf schema and generates its code. Without it, the project gets an example schema.
- The project has a `spikard.toml`, and an `.mcp.json` that connects a coding agent to the MCP server.
- An existing README or `.gitignore` stays. Any other existing file is a `write_conflict`.
- Each language has its own rules for names. `my-service` is not valid for Python.

## Generate

Check a schema first. This writes nothing:

```bash
spikard validate openapi api/openapi.yaml --lang python
```

OpenAPI, for models and handlers of a REST API:

```bash
spikard generate openapi api/openapi.yaml --lang python --dto msgspec --dry-run
spikard generate openapi api/openapi.yaml --lang python --dto msgspec
```

AsyncAPI 3.0, for WebSocket channels and server-sent events:

```bash
spikard generate asyncapi api/asyncapi.yaml --lang typescript --out src/generated
```

OpenRPC, for JSON-RPC 2.0:

```bash
spikard generate jsonrpc api/openrpc.json --lang ruby
```

Protobuf, for messages and gRPC services:

```bash
spikard generate protobuf proto/user.proto --lang python --include proto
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
spikard generate graphql blog.graphql --lang rust --target types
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

## Project file

`spikard generate` without a kind generates everything that `spikard.toml` lists:

```bash
cat > spikard.toml <<'EOF'
[generate]
lang = "python"

[[generate.openapi]]
schema = "api/openapi.yaml"
EOF
spikard generate --dry-run
spikard generate
```

## Options

| Option | Meaning |
| --- | --- |
| `--lang` | `python`, `typescript`, `rust`, `ruby`, `php` or `elixir`. Required unless `spikard.toml` names one |
| `--out` | Directory to write to. The default is `out` of `spikard.toml`, else `generated`. The command names the files |
| `--stdout` | Print the code of a generator that writes one file |
| `--dry-run` | Print the plan for every file and write nothing |
| `--force` | Replace files that Spikard did not generate, and the handler skeletons that you may have edited |
| `--dto` | OpenAPI and AsyncAPI: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP |
| `--target` | GraphQL: `all`, `types`, `resolvers`, `schema`, or `rbs` for Ruby. Protobuf: `all`, `messages` or `services` |
| `--include` | Protobuf: a directory for imports. Repeat it for more |
| `--schema` | SQL: a file with the table definitions. Required, repeat it for more |
| `--dialect` | SQL: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake` |
| `--decimal-mode` | SQL: `string-pattern` keeps the precision of a decimal, `number` does not |
| `--strict` | SQL: reject a column type that would become any JSON |
| `--root` | Directory that relative paths start in and that no path leaves |
| `--format` | `text` or `json` |

Generation runs no compiler and no formatter. `spikard doctor` finds the language tools of a project and runs its type checks, linters and builds.

## Errors

With `--format json`, a failed command prints one document. A failed MCP call returns the same:

```json
{
  "error": {
    "code": "write_conflict",
    "message": "...",
    "causes": [],
    "location": { "path": "generated/openapi_handlers.py", "line": null, "column": null },
    "hint": "..."
  }
}
```

Branch on `code`, not on `message`. Follow `hint` if there is one, else look the code up before you retry:

```bash
spikard explain write_conflict
```

| Exit code | Codes |
| --- | --- |
| 1 | `internal_error` |
| 2 | `usage_error`, `path_outside_root`, `path_unresolvable`, `no_project_root` |
| 3 | `input_not_found`, `invalid_input` |
| 5 | `write_conflict` |

`spikard validate` also exits with 3 for an invalid schema, and `spikard doctor` with 6 when a check failed or none could run.

On a `write_conflict`, nothing was written. Pass `--force` only if the user agrees to lose the files.
