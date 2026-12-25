<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:ee493c034ed181b5051318c02a5ee2790f30ea3b443ba485160999bd64f513bf
Source-Hash: blake3:bb0fd288f5c7d674b77acf3ab8fb63141930e59188cfcfdac6fa4e12c631117f
Schema-Version: v1
-->

# Scaffold and generate

The command `spikard` creates projects and writes code from API schemas. The language packages do not contain it:

```bash
brew install goldziher/tap/spikard
```

`cargo binstall spikard-cli` installs the same command, and so does `npm install -g @spikard/cli` from the first release that publishes this npm package. If `spikard explain --help` fails, the installed version is older than this skill: follow the `--help` of that version.

## State of the generated code

The generators write models and handler stubs. The OpenAPI and OpenRPC output for Python, Ruby and Rust and the AsyncAPI output for Rust use the names that the packages export: complete the handler file. Do not expect this other output to run with the current packages:

- `spikard init`: the applications for Python, TypeScript, PHP and Elixir import names that the packages do not export.
- OpenAPI: the output for TypeScript can fail the type check, because it imports the types `TypedRequest` and `TypedResponse`. The output for PHP has controllers that no application calls.
- AsyncAPI: the packages for Python, TypeScript and Ruby have no WebSocket or SSE routes. There is no output for PHP and Elixir.
- OpenRPC: the output for PHP and Elixir is a dispatcher that no application calls.
- Elixir: most of the output uses modules that the package does not have.

A command that succeeds and a schema that is valid do not prove that the code runs. Work like this:

1. Generate.
2. Implement the operations in the handler file. If the output is in the list above, keep its models and write the application and the handlers yourself, as in the reference of the language.
3. Do not edit a file whose header forbids it: the next run replaces it.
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

The output directory gets files of two owners. A run replaces the files of Spikard. It creates the handler file once and then leaves it to you, unless you pass `--force`:

| Language | Spikard replaces | You own |
| --- | --- | --- |
| Python | `__init__.py`, `models.py`, `routes.py`, `client.py`, `test_operations.py` | `handlers.py` |
| TypeScript | `models.ts`, `routes.ts`, `client.ts`, `operations.test.ts` | `handlers.ts` |
| Rust | `mod.rs`, `models.rs`, `routes.rs`, `client.rs`, `tests.rs` | `handlers.rs` |
| Ruby | `models.rb`, `routes.rb`, `client.rb`, `operations_spec.rb` | `handlers.rb` |
| PHP | `Models.php`, `Routes.php` | `Handlers.php` |
| Elixir | `router.ex` | `handlers.ex` |

After a change to the schema, generate again and add the missing operations to the handler file. The type checker, the compiler or the start of the application names them. The generated tests call every operation and fail until you write the handlers.

AsyncAPI 3.0, for WebSocket channels and server-sent events, with the same two owners of the files:

```bash
spikard generate asyncapi api/asyncapi.yaml --lang rust --out src/generated
```

OpenRPC, for JSON-RPC 2.0, also with a handler file of yours:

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

## Check for stale output

After `spikard generate`, `--check` fails with exit code 4 if a run would change a file, and `--diff` prints the changes as a patch. Both write nothing. Use `--check` in CI:

```bash
spikard generate openapi api/openapi.yaml --lang python
spikard generate openapi api/openapi.yaml --lang python --check
spikard generate openapi api/openapi.yaml --lang python --diff
```

A handler file that you edited is not stale.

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
| `--stdout` | OpenAPI, GraphQL and Protobuf: print the code and write nothing |
| `--dry-run` | Print the plan for every file and write nothing |
| `--check` | Write nothing, and fail with exit code 4 if a run would change a file |
| `--diff` | Write nothing, and print what a run would change as a patch. Not together with `--check` |
| `--force` | Replace files that Spikard did not generate, and the handler skeletons that you may have edited |
| `--dto` | OpenAPI and AsyncAPI: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP |
| `--target` | GraphQL: `all`, `types`, `resolvers`, `schema`, or `rbs` for Ruby. Protobuf: `all`, `messages` or `services` |
| `--include` | Protobuf: a directory for imports. Repeat it for more |
| `--schema` | SQL: a file with the table definitions. Required, repeat it for more |
| `--dialect` | SQL: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake` |
| `--decimal-mode` | SQL: `string-pattern` keeps the precision of a decimal, `number` does not |
| `--strict` | OpenAPI: fail if the schema has something that the code does not carry. SQL: reject a column type that would become any JSON |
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
    "location": { "path": "generated/routes.py", "line": null, "column": null, "pointer": null },
    "hint": "..."
  }
}
```

A place in a schema is a line and a column, or a JSON Pointer in `pointer`. Branch on `code`, not on `message`. Follow `hint` if there is one, else look the code up before you retry:

```bash
spikard explain write_conflict
```

| Exit code | Codes |
| --- | --- |
| 1 | `internal_error` |
| 2 | `usage_error`, `path_outside_root`, `path_unresolvable`, `no_project_root` |
| 3 | `input_not_found`, `invalid_input` |
| 4 | `stale_output` |
| 5 | `write_conflict` |

`spikard validate` also exits with 3 for an invalid schema, and `spikard doctor` with 6 when a check failed or none could run.

On a `write_conflict`, nothing was written. Pass `--force` only if the user agrees to lose the files.
