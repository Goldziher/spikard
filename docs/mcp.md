---
title: "MCP Server"
---

## MCP Server

The Spikard CLI ships a [Model Context Protocol](https://modelcontextprotocol.io) server, so a coding
agent can scaffold projects and drive every codegen pipeline without a human typing commands.

It is built on [`rmcp`](https://crates.io/crates/rmcp) and is **enabled by default** — the `mcp`
feature is in `spikard-cli`'s default feature set, and every published binary has it.

!!! warning "Experimental"

    Spikard is experimental and pre-1.0. Tool names and parameters may change between releases.

### Install

```bash
brew install goldziher/tap/spikard    # needs Homebrew
cargo binstall spikard-cli            # needs cargo and cargo-binstall
npm install -g @spikard/cli           # needs Node.js, and a release that publishes the package
```

The npm package is not in the registry yet.

Each of them installs a prebuilt binary, so none compiles Rust. The [releases page](https://github.com/Goldziher/spikard/releases)
has the same binaries as archives named `spikard-cli-<version>-<target>`: unpack one and put `spikard` on your `PATH`.
There are binaries for Linux with glibc 2.28 or later (x86-64 and arm64), macOS on Apple silicon and Windows on x86-64.

### Transports

| Transport | Availability | Command |
|---|---|---|
| stdio | default | `spikard mcp` |
| streamable HTTP | default, through the `mcp-http` feature | `spikard mcp --transport http --host 127.0.0.1 --port 3001` |

`--transport` defaults to `stdio`, `--host` to `127.0.0.1` and `--port` to `3001`. The
published binaries use the default features, so they include both transports after 0.17. A build with
`--no-default-features --features mcp` serves stdio only.

### Protocol revision

The server supports MCP revision `2026-07-28` and no other. A client names the revision in the `_meta` of every
request, and asks with `server/discover` what the server offers. There is no `initialize` handshake: a client that
sends one gets error `-32022`, whose `data.supported` names the revision. Your client needs to support
`2026-07-28`. See
[MCP protocol revision](concepts/versioning.md#mcp-protocol-revision) in the stability policy.

### Project root

The server reads and writes files below one directory, the project root. It uses the first of these:

1. `--root <directory>`.
2. The closest directory with a `spikard.toml`, from the working directory upwards. An empty file is enough.
3. With stdio, the first root that the client names through MCP roots and that exists on this machine. The
   server asks for the roots during each tool call that needs one, with an `input_required` result.

Without any of them, a call that needs the project root fails with the error code `no_project_root`. Over HTTP,
the server does not start. It never falls back to the working directory, which belongs to whatever started it.

Relative paths in a tool call start at the root. A path that leaves the root, also through `..`, a
symbolic link or an import in a schema, fails with `path_outside_root`.

### Client configuration

#### Claude Code

```bash
claude mcp add spikard -- spikard mcp --root /path/to/project
```

#### Cursor, Claude Desktop, and other JSON-configured clients

```json
{
  "mcpServers": {
    "spikard": {
      "command": "spikard",
      "args": ["mcp", "--root", "/path/to/project"]
    }
  }
}
```

You can leave out `--root` for a client that supports MCP roots, or when the client starts the server in a
project with a `spikard.toml`.

### HTTP transport

Start the server yourself and point the client at `http://127.0.0.1:3001/mcp`:

```bash
export SPIKARD_MCP_TOKEN="$(openssl rand -hex 32)"
spikard mcp --transport http --root /path/to/project
```

- **Token**: every request needs `Authorization: Bearer <token>`; any other request answers 401. The token
  comes from `SPIKARD_MCP_TOKEN`. It needs at least 32 characters, which may be letters, digits and
  `-._~+/=`. Without the variable, the server generates a token for the run and prints it once to stderr.
- **Address**: the server listens on loopback addresses only. `--host` takes an IP address or `localhost`,
  and an address that other machines can reach also needs `--allow-non-loopback`. The traffic, including the
  token, is not encrypted, so put a TLS proxy in front of such a server.
- **Browsers**: a request with the `Origin` header of another website is refused.
- **Project root**: HTTP does not ask the client for its roots, so pass `--root` or add a `spikard.toml`.

```json
{
  "mcpServers": {
    "spikard": {
      "url": "http://127.0.0.1:3001/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```

The names of these keys differ between clients.

A project from `spikard init` has an `.mcp.json` with this server.

### Tools

The server exposes thirteen tools.

#### Project setup

| Tool | Read-only | What it does |
|---|---|---|
| `init_project` | no | Initialize a new Spikard project in the requested language and return the created files and next steps. |
| `get_features` | yes | Return the languages, packages, support tiers and generators of this Spikard version. |
| `explain_error` | yes | Explain an error code that a Spikard tool or command returned: what it means, how to fix it, and the exit code of the CLI. |
| `doctor` | no | Find the language tools of a project, run its type checks, linters and builds, and report which tools are missing and which checks failed. |

#### Application tools

| Tool | Read-only | What it does |
|---|---|---|
| `export_tools` | yes | Return the MCP tool definitions of the operations of an OpenAPI 3.1 document that have the `x-spikard-tool` extension. See [Tools export](cli/usage.md#tools-export). |

#### Specification codegen

| Tool | Read-only | What it does |
|---|---|---|
| `generate_project` | no | Generate everything that the `spikard.toml` of the project lists. |
| `generate_openapi` | no | Generate Spikard server handlers from an OpenAPI schema. |
| `generate_asyncapi_handlers` | no | Generate models, routes, handlers and a test of every channel from an AsyncAPI schema, for Rust, Python, TypeScript or Ruby. |
| `generate_jsonrpc` | no | Generate JSON-RPC handlers from an OpenRPC schema. |
| `generate_graphql` | no | Generate GraphQL types, resolvers, or schema definitions for a target language. The generator is a preview, outside the stability policy. |
| `generate_protobuf` | no | Generate Protobuf messages and gRPC services for a target language. |
| `validate` | yes | Check whether code can be generated from an OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf or SQL schema. Returns `valid` and diagnostics with their locations, and writes nothing. |

#### SQL to HTTP

| Tool | Read-only | What it does |
|---|---|---|
| `generate_sql` | no | Preview: write route metadata, an OpenAPI 3.1 document and a language sidecar for annotated SQL queries, as JSON files. It writes no handlers; pass the OpenAPI document to generate_openapi for handler skeletons. |

`doctor` is the only tool that runs programs. The generators need no language toolchain.

### Writing files

A tool that writes files plans every file first and returns the plan with one action for each file:

| Action | Meaning |
|---|---|
| `create` | Nothing is there yet. |
| `overwrite-generated` | Spikard generated the file and replaces it. |
| `skip-user-owned` | Spikard created the file for you to edit, so it stays as it is. |
| `conflict` | Spikard did not generate the file. The run stops before the first write. |
| `overwrite-forced` | `force` replaces a file that would be skipped or be a conflict. |

`dry_run` returns the plan and writes nothing. The `generate_*` tools also take `check`, which fails with the code
`stale_output` if a run would change a file, and `diff`, which returns the changes as a patch. Neither writes a file.
`force` replaces files that are not Spikard's. With `stdout`, `generate_openapi`, `generate_graphql` and
`generate_protobuf` write nothing and return the code in `inline_code`. `warnings` lists what needs a look although the
run succeeded.

### Errors

A failed tool call has `isError: true`, and its structured content is one document:

```json
{
  "error": {
    "code": "path_outside_root",
    "message": "'../api.yaml' is outside the project root '/path/to/project'",
    "causes": [],
    "location": { "path": "../api.yaml", "line": null, "column": null, "pointer": null },
    "hint": "..."
  }
}
```

`code` is stable within a release and is the field to branch on. `causes` runs from the direct cause to the
root cause. `explain_error` returns the explanation and the fixes of a `code`. `location` and `hint` can be `null`.
A place in a schema is a line and a column, or a JSON Pointer in `pointer`. The CLI prints the same document with
`--format json`.

### Changes from 0.17

- `output` is now `out` and names a directory. `language` has no default, and `generate_sql` takes one language. See the
  [migration note](migration/v0.18-to-v0.19.md).
- The server needs a project root: add `--root`, or a `spikard.toml`.
- Paths outside the project root are refused.
- Existing files that Spikard did not generate are no longer replaced without `force`.
- The HTTP endpoint is `/mcp`, needs a bearer token and refuses non-loopback addresses by default.
- Errors are structured documents instead of text.
- Generation no longer runs language toolchains. Call `doctor` for the checks.
- `generate_asyncapi_fixtures`, `generate_asyncapi_test_app`, `generate_asyncapi_bundle` and `generate_php_dto` are gone.

### A worked agent flow

The tools compose into the codegen-first workflow the toolkit is built around. A typical agent session:

1. **`init_project`** — scaffold a project in the target language and get back the created files.
2. **`generate_openapi`** — turn an existing OpenAPI document into typed handlers and validators for
   that language.
3. **`generate_sql`** — point at annotated `.sql` files and get routes, an OpenAPI 3.1 spec and a
   sidecar as JSON, without handlers (preview). Query parsing and type inference come from
   [scythe](https://github.com/Goldziher/scythe); Spikard overlays the HTTP vocabulary. See the
   [SQL codegen guide](guides/sql-codegen.md).
4. **`validate`** — check a schema of any kind before generating from it, since it is read-only and safe to
   call speculatively. An invalid schema is a result with `valid: false`, not a failed call.
5. **`generate_asyncapi_handlers`** — turn the event schema into routes, handlers and a test that
   exchanges one message on every channel.
6. **`explain_error`** — when a call fails, look up its `code` instead of guessing at the cause.

Because every step writes real files rather than mutating hidden state, the diff is reviewable — the
agent generates, and a human reads the output before it ships.

### Related

- [CLI usage](cli/usage.md) — the same operations as direct commands.
- [Code generation](guides/code-generation.md) — what each generator emits.
- [SQL codegen](guides/sql-codegen.md) — the full annotation reference.

### Tool reference

<!-- begin generated: mcp-tools -->

#### `doctor`

Find the language tools of a project, run its type checks, linters and builds, and report which tools are missing and which checks failed. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `directory` | path | `"."` | Root of the project to check |
| `languages` | list of `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` | `[]` | Language to check (default: every language with a manifest in the project). Repeat for multiple. |

#### `explain_error`

Explain an error code that a Spikard tool or command returned: what it means, how to fix it, and the exit code of the CLI. Read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `code` | `usage_error`, `path_outside_root`, `path_unresolvable`, `no_project_root`, `input_not_found`, `invalid_input`, `stale_output`, `write_conflict`, `internal_error` | required | The `code` of an error report |

#### `export_tools`

Return the MCP tool definitions of the operations of an OpenAPI 3.1 document that have the x-spikard-tool extension, sorted by name, and write nothing. Read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `spec` | path | required | Path to an `OpenAPI` 3.1 document, in JSON or YAML, whose operations with `x-spikard-tool` are the tools |

#### `generate_asyncapi_handlers`

Generate models, routes, handlers and a test of every channel from an AsyncAPI schema, for Rust, Python, TypeScript or Ruby. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `dto` | `dataclass`, `msgspec`, `zod`, `dry-schema`, `serde`, `readonly-class` |  | How models are declared; each value belongs to one language, and without one the language's default applies |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Language to generate code for. Required unless `generate.lang` in spikard.toml names one |
| `out` | path |  | Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else `generated` |
| `schema` | path | required | Path to the `AsyncAPI` schema file (JSON or YAML) |

#### `generate_graphql`

Generate GraphQL types, resolvers, or schema definitions for a target language. The generator is a preview, outside the stability policy. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Language to generate code for. Required unless `generate.lang` in spikard.toml names one |
| `out` | path |  | Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else `generated` |
| `schema` | path | required | Path to the GraphQL schema file (.graphql, .gql, or .json for introspection) |
| `stdout` | boolean | `false` | Return the code instead of writing it to a file; the CLI prints it. Not together with a directory |
| `target` | `all`, `types`, `resolvers`, `schema`, `rbs` | `"all"` | Part of the schema to generate code for; `rbs` exists for Ruby only |

#### `generate_jsonrpc`

Generate JSON-RPC handlers from an OpenRPC schema. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Language to generate code for. Required unless `generate.lang` in spikard.toml names one |
| `out` | path |  | Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else `generated` |
| `schema` | path | required | Path to the `OpenRPC` schema file (JSON or YAML) |

#### `generate_openapi`

Generate Spikard server handlers from an OpenAPI schema. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `dto` | `dataclass`, `msgspec`, `zod`, `dry-schema`, `serde`, `readonly-class` |  | How models are declared; each value belongs to one language, and without one the language's default applies |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Language to generate code for. Required unless `generate.lang` in spikard.toml names one |
| `out` | path |  | Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else `generated` |
| `schema` | path | required | Path to the `OpenAPI` schema file (JSON or YAML) |
| `stdout` | boolean | `false` | Return the models, the routes and the handlers as one text instead of writing them to files; the CLI prints it. Not together with a directory |
| `strict` | boolean | `false` | Fail if the schema has a construct that the code does not carry, instead of returning a warning |

#### `generate_project`

Generate everything that the spikard.toml of the project lists. Prefer this to the other generate tools if the project has a spikard.toml with targets. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |

#### `generate_protobuf`

Generate Protobuf messages and gRPC services for a target language. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |
| `include` | list of path | `[]` | Additional directory used to resolve imported .proto files. Repeat for multiple. |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Language to generate code for. Required unless `generate.lang` in spikard.toml names one |
| `out` | path |  | Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else `generated` |
| `schema` | path | required | Path to the .proto schema file |
| `stdout` | boolean | `false` | Return the code instead of writing it to a file; the CLI prints it. Not together with a directory |
| `target` | `all`, `messages`, `services` | `"all"` | Part of the schema to generate code for |

#### `generate_sql`

Preview: write route metadata, an OpenAPI 3.1 document and a language sidecar for annotated SQL queries, as JSON files. It writes no handlers; pass the OpenAPI document to generate_openapi for handler skeletons. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `api_title` | string | `"Generated API"` | API title in the `OpenAPI` spec |
| `api_version` | string | `"0.1.0"` | API version in the `OpenAPI` spec |
| `check` | boolean | `false` | Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4, if a run would change a file. |
| `decimal_mode` | `string-pattern`, `number` | `"string-pattern"` | How decimals appear in JSON: `string-pattern` is lossless, `number` is lossy |
| `dialect` | `postgresql`, `mysql`, `sqlite`, `mssql`, `oracle`, `snowflake` | `"postgresql"` | SQL dialect of the schema and the queries |
| `diff` | boolean | `false` | Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `force` | boolean | `false` | Replace existing files that Spikard did not generate, and handler skeletons that exist |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Language to generate code for. Required unless `generate.lang` in spikard.toml names one |
| `no_openapi` | boolean | `false` | Do not write the `OpenAPI` 3.1 spec |
| `out` | path |  | Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else `generated` |
| `queries` | path | required | Directory or single file with `.sql` queries annotated with `-- @http <METHOD> <PATH>` etc. |
| `schema` | list of path | required | Path to schema DDL, a file or a directory. Repeat for multiple; at least one is required. |
| `strict` | boolean | `false` | Fail on unrecognised neutral types instead of falling back to any JSON |

#### `get_features`

Return the languages, packages, support tiers and generators of this Spikard version. Read-only.

No parameters.

#### `init_project`

Initialize a new Spikard project in the requested language and return the created files and next steps. Not read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `directory` | path | `"."` | Directory in which the project directory is created |
| `dry_run` | boolean | `false` | Report what would be written and write nothing |
| `force` | boolean | `false` | Replace files that exist in the project directory |
| `from` | path |  | Schema to make the project from: `OpenAPI`, `AsyncAPI`, `OpenRPC`, GraphQL or Protobuf. It is copied to `api/` unless it is in the project directory, and its code is generated in the same run |
| `here` | boolean | `false` | Create the project in the directory itself, such as a cloned repository, not in a new one named after the project |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` | `"python"` | Language of the project |
| `name` | string | required | Name of the project to create |

#### `validate`

Check whether code can be generated from an OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf or SQL schema. Returns `valid` and diagnostics with their locations, and writes nothing. Read-only.

| Parameter | Type or values | Default | Description |
|---|---|---|---|
| `dialect` | `postgresql`, `mysql`, `sqlite`, `mssql`, `oracle`, `snowflake` |  | SQL dialect of the DDL and the queries. For `sql` only (default: `postgresql`) |
| `include` | list of path | `[]` | Additional directory used to resolve imported .proto files. For `protobuf` only |
| `kind` | `openapi`, `asyncapi`, `openrpc`, `graphql`, `protobuf`, `sql` | required | Kind of the schema |
| `language` | `python`, `typescript`, `rust`, `ruby`, `php`, `elixir` |  | Check the generator of this language only (default: those of every language that has one for the kind) |
| `schema` | list of path | `[]` | Path to schema DDL, a file or a directory. For `sql` only, where at least one is required |
| `spec` | path | required | Path to the schema file; for `sql`, to a file or directory with annotated queries |

<!-- end generated: mcp-tools -->

### Error codes

<!-- begin generated: mcp-errors -->

| Code | CLI exit code | Meaning |
|---|---|---|
| `usage_error` | 2 | An argument is missing, unknown or not valid. |
| `path_outside_root` | 2 | A path of the request, or an import of the schema, leaves the project root. |
| `path_unresolvable` | 2 | A path cannot be followed, for example because of a dangling symbolic link. |
| `no_project_root` | 2 | There is no project root, or it is not a readable directory. |
| `input_not_found` | 3 | A file or directory to read does not exist. |
| `invalid_input` | 3 | A schema or spikard.toml is not valid, or code cannot be generated from it. |
| `stale_output` | 4 | `check` found files that a run would change. Nothing was written. |
| `write_conflict` | 5 | Files that Spikard did not generate would be overwritten. They stay as they are. |
| `internal_error` | 1 | The operation failed for a reason other than the request, such as a failed write. |

<!-- end generated: mcp-errors -->
