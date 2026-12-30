<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:4e6c74265f03dafd3bfb0fb908e14d6c71c621ccf6c9c8cb17f401ff58a1e00d
Source-Hash: blake3:254c9c3e9bda5c95a10c653459a3bb5999213aaac072757c667c6e643a020f4b
Schema-Version: v1
-->

# Scaffold and generate

The command `spikard` creates projects and writes code from API schemas. The language packages do not contain it:

```bash
brew install goldziher/tap/spikard
```

`cargo binstall spikard-cli` installs the same command, and so does `npm install -g @spikard/cli` from the first release that publishes this npm package. If `spikard explain --help` fails, the installed version is older than this skill: follow the `--help` of that version.

## State of the generated code

A command that succeeds does not prove that the code runs: generation does not load the packages. Some output uses names that the packages do not have, or needs more work:

| Output | State |
| --- | --- |
| `spikard init` | A small application with a health route, on the `App` of the package. The PHP project needs the extension and the PHP library first, because Packagist serves only the extension |
| OpenAPI | Runs for Python, TypeScript, Ruby and Rust. No application calls the PHP controllers. The Elixir code uses a module that the package does not have |
| AsyncAPI | Runs for Rust only. The packages for Python, TypeScript and Ruby have no WebSocket or SSE routes. There is no output for PHP and Elixir |
| OpenRPC | An application for Python, TypeScript, Ruby and Rust. PHP and Elixir get a dispatcher that you call from your own route |
| GraphQL | Types, resolver stubs and a schema. Only Rust can serve a GraphQL route, with the crate `spikard-graphql`. The code for Python needs the package `ariadne` and the code for Ruby the gem `graphql`, which you install yourself. The Elixir code uses a module that the package does not have |
| Protobuf | Types and stubs, without a server and without the binary format. The Elixir code uses a module that the package does not have |
| SQL | JSON files, no code |

The PHP and Elixir generators, and those for GraphQL, Protobuf and SQL, are previews.

1. Start a new project with `spikard init`, and write its routes as the reference of the language shows.
2. Generate into a directory of its own, and implement the operations in the handler file.
3. Where the output does not run, keep the models and write the handlers yourself, as the reference of the language shows.
4. Do not edit a file whose header forbids it: the next run replaces it.
5. Start the application and send a request.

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

OpenAPI 3.0 or 3.1, for the models, the routes and the handlers of a REST API. Python, TypeScript, Ruby and Rust also get a typed client and one test for each operation:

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

After a change to the schema, generate again and add the missing operations to the handler file. The type checker, the compiler or the start of the application names them. The generated tests call every operation and fail until you write the handlers. Read the warnings of the command: they name what the code does not carry.

The routes for Python, TypeScript, Ruby and Rust check the `security` of the document. PHP and Elixir code checks no credentials. The handler file reads the secrets from the environment, and has functions for the schemes that Spikard cannot check. Those functions answer 401 until you write them.

AsyncAPI 3.0, for WebSocket channels and server-sent events, with the same two owners of the files:

```bash
spikard generate asyncapi api/asyncapi.yaml --lang rust --out src/generated
```

OpenRPC 1.3, for JSON-RPC 2.0, also with a handler file of yours, and without tests:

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

This writes `handlers.json`, `openapi.json` and `spikard-sql.json`, and no handler. Pass `openapi.json` to `spikard generate openapi` for handlers. You write the database access.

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
| `--dto` | OpenAPI and AsyncAPI: `dataclass` or `msgspec` for Python, `zod` for TypeScript, `dry-schema` for Ruby, `serde` for Rust, `readonly-class` for PHP. A `dataclass` does not enforce limits such as a minimum length, `msgspec` does |
| `--target` | GraphQL: `all`, `types`, `resolvers`, `schema`, or `rbs` for Ruby. Protobuf: `all`, `messages` or `services` |
| `--include` | Protobuf: a directory for imports. Repeat it for more |
| `--schema` | SQL: a file with the table definitions. Required, repeat it for more |
| `--dialect` | SQL: `postgresql` (default), `mysql`, `sqlite`, `mssql`, `oracle` or `snowflake` |
| `--decimal-mode` | SQL: `string-pattern` keeps the precision of a decimal, `number` does not |
| `--strict` | OpenAPI: fail if the schema has something that the code does not carry. SQL: reject a column type that would become any JSON |
| `--root` | Directory that relative paths start in and that no path leaves |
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
