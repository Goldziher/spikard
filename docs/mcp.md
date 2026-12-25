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

### Project root

The server reads and writes files below one directory, the project root. It uses the first of these:

1. `--root <directory>`.
2. The closest directory with a `spikard.toml`, from the working directory upwards. An empty file is enough.
3. With stdio, the first root that the client names through MCP roots and that exists on this machine.

The server stops with the error code `no_project_root` when none of them applies. It never falls back to
the working directory, which belongs to whatever started the server.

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

The server exposes twelve tools.

#### Project setup

| Tool | Read-only | What it does |
|---|---|---|
| `init_project` | no | Initialize a new Spikard project in the requested language and return the created files and next steps. |
| `get_features` | yes | Return the languages, packages, support tiers and generators of this Spikard version. |
| `explain_error` | yes | Explain an error code that a Spikard tool or command returned: what it means, how to fix it, and the exit code of the CLI. |
| `doctor` | no | Find the language tools of a project, run its type checks, linters and builds, and report which tools are missing and which checks failed. |

#### Specification codegen

| Tool | Read-only | What it does |
|---|---|---|
| `generate_project` | no | Generate everything that the `spikard.toml` of the project lists. |
| `generate_openapi` | no | Generate Spikard server handlers from an OpenAPI schema. |
| `generate_asyncapi_handlers` | no | Generate AsyncAPI handler scaffolding for a target language. |
| `generate_jsonrpc` | no | Generate JSON-RPC handlers from an OpenRPC schema. |
| `generate_graphql` | no | Generate GraphQL types, resolvers, or schema definitions for a target language. |
| `generate_protobuf` | no | Generate Protobuf messages and gRPC services for a target language. |
| `validate` | yes | Check whether code can be generated from an OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf or SQL schema. Returns `valid` and diagnostics with their locations, and writes nothing. |

#### SQL to HTTP

| Tool | Read-only | What it does |
|---|---|---|
| `generate_sql` | no | Generate routes, an OpenAPI 3.1 spec, and a language sidecar from annotated SQL queries (via scythe). |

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

`dry_run` returns the plan and writes nothing. `force` replaces files that are not Spikard's. With
`stdout`, a generator of one file writes nothing and returns the code in `inline_code`. `warnings` lists what
needs a look although the run succeeded.

### Errors

A failed tool call has `isError: true`, and its structured content is one document:

```json
{
  "error": {
    "code": "path_outside_root",
    "message": "'../api.yaml' is outside the project root '/path/to/project'",
    "causes": [],
    "location": { "path": "../api.yaml", "line": null, "column": null },
    "hint": "..."
  }
}
```

`code` is stable within a release and is the field to branch on. `causes` runs from the direct cause to the
root cause. `explain_error` returns the explanation and the fixes of a `code`. `location` and `hint` can be `null`, and the line and column of a location
are set only when the parser reports them. The CLI prints the same document with `--format json`.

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
3. **`generate_sql`** — point at annotated `.sql` files and get routes, an OpenAPI 3.1 spec, and a
   typed sidecar. Query parsing and type inference come from
   [scythe](https://github.com/Goldziher/scythe); Spikard overlays the HTTP vocabulary. See the
   [SQL codegen guide](guides/sql-codegen.md).
4. **`validate`** — check a schema of any kind before generating from it, since it is read-only and safe to
   call speculatively. An invalid schema is a result with `valid: false`, not a failed call.
5. **`explain_error`** — when a call fails, look up its `code` instead of guessing at the cause.

Because every step writes real files rather than mutating hidden state, the diff is reviewable — the
agent generates, and a human reads the output before it ships.

### Related

- [CLI usage](cli/usage.md) — the same operations as direct commands.
- [Code generation](guides/code-generation.md) — what each generator emits.
- [SQL codegen](guides/sql-codegen.md) — the full annotation reference.
