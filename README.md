<!-- markdownlint-disable MD033 MD041 -->
<div align="center">

<img src="https://raw.githubusercontent.com/Goldziher/spikard/main/docs/assets/spikard-banner.svg" alt="spikard - polyglot web toolkit" width="820">

**One web toolkit, every language.**

Spikard is a codegen-first web toolkit: one Rust core, and 14 language bindings that alef generates from it. It is for teams that write services in more than one language, and that want an API contract (OpenAPI, AsyncAPI, GraphQL SDL, OpenRPC or Protobuf) to come before the handlers. Its goal is the same Rust routing, validation and middleware in every language that has a server (the [features page](https://goldziher.github.io/spikard/features/) shows what each binding has today), with one command-line tool that writes types and handler stubs from the contract, for you or for a coding agent over MCP.

**Rust core** · Python · TypeScript · Ruby · PHP · Elixir · Go · Java · C# · Kotlin · Dart · Swift · Zig · WASM · C FFI

<div align="center" style="display: flex; flex-wrap: wrap; gap: 8px; justify-content: center; margin: 20px 0;">
  <!-- Built with alef -->
  <a href="https://github.com/xberg-io/alef">
    <img src="https://img.shields.io/badge/built%20with-alef%20%D7%90-007ec6?style=flat-square" alt="Built with alef">
  </a>

  <!-- Language bindings -->
  <a href="https://crates.io/crates/spikard">
    <img src="https://img.shields.io/crates/v/spikard?color=007ec6&style=flat-square" alt="Rust">
  </a>
  <a href="https://pypi.org/project/spikard/">
    <img src="https://img.shields.io/pypi/v/spikard?color=007ec6&style=flat-square" alt="Python">
  </a>
  <a href="https://www.npmjs.com/package/@spikard/node">
    <img src="https://img.shields.io/npm/v/@spikard/node?color=007ec6&style=flat-square" alt="Node.js">
  </a>
  <a href="https://www.npmjs.com/package/@spikard/node-wasm">
    <img src="https://img.shields.io/npm/v/@spikard/node-wasm?color=007ec6&style=flat-square" alt="WASM">
  </a>
  <a href="https://rubygems.org/gems/spikard">
    <img src="https://img.shields.io/gem/v/spikard?color=007ec6&style=flat-square" alt="Ruby">
  </a>
  <a href="https://packagist.org/packages/goldziher/spikard">
    <img src="https://img.shields.io/packagist/v/goldziher/spikard?color=007ec6&style=flat-square" alt="PHP">
  </a>
  <a href="https://hex.pm/packages/spikard">
    <img src="https://img.shields.io/hexpm/v/spikard?color=007ec6&style=flat-square" alt="Elixir">
  </a>
  <a href="https://central.sonatype.com/artifact/dev.spikard/spikard">
    <img src="https://img.shields.io/maven-central/v/dev.spikard/spikard?color=007ec6&style=flat-square" alt="Java">
  </a>
  <a href="https://github.com/Goldziher/spikard/releases">
    <img src="https://img.shields.io/github/v/tag/Goldziher/spikard?label=Go&color=007ec6&style=flat-square" alt="Go">
  </a>
  <a href="https://www.nuget.org/packages/Spikard/">
    <img src="https://img.shields.io/nuget/v/Spikard?color=007ec6&style=flat-square" alt="C#">
  </a>
  <a href="https://central.sonatype.com/artifact/dev.spikard/spikard">
    <img src="https://img.shields.io/maven-central/v/dev.spikard/spikard?label=Kotlin&color=007ec6&style=flat-square" alt="Kotlin">
  </a>
  <a href="https://pub.dev/packages/spikard">
    <img src="https://img.shields.io/pub/v/spikard?color=007ec6&style=flat-square" alt="Dart">
  </a>
  <a href="https://github.com/Goldziher/spikard/tree/main/packages/swift">
    <img src="https://img.shields.io/badge/Swift-Spikard-007ec6?style=flat-square" alt="Swift">
  </a>
  <a href="https://github.com/Goldziher/spikard/tree/main/packages/zig">
    <img src="https://img.shields.io/badge/Zig-spikard-007ec6?style=flat-square" alt="Zig">
  </a>
  <a href="https://github.com/Goldziher/spikard/tree/main/crates/spikard-ffi">
    <img src="https://img.shields.io/badge/C%20FFI-007ec6?style=flat-square" alt="C FFI">
  </a>
  <a href="https://github.com/Goldziher/homebrew-tap">
    <img src="https://img.shields.io/badge/Homebrew-007ec6?style=flat-square&logo=homebrew&logoColor=white" alt="Homebrew">
  </a>

  <!-- Project info -->
  <a href="https://github.com/Goldziher/spikard/blob/main/LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-007ec6?style=flat-square" alt="License">
  </a>
</div>

[Install](#installation) · [Why spikard](#why-spikard) · [Comparison](https://goldziher.github.io/spikard/comparison/) · [Quick example](#quick-example) · [MCP server](#mcp-server) · [Docs](https://goldziher.github.io/spikard)

</div>

---

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases, and not every binding is at
> the same level of maturity. It is not yet recommended for production.
>
> That is also the invitation: this is the point where feedback actually shapes the design. If you try
> it and something is wrong, awkward, or missing, please
> [open an issue](https://github.com/Goldziher/spikard/issues). If you want to help,
> [good first issues](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
> are scoped to be finishable in an evening, and [CONTRIBUTING.md](CONTRIBUTING.md) explains the
> generated-bindings workflow.

## Binding tiers

| Tier from 1.0.0 | Bindings | Promise |
| --- | --- | --- |
| 1: stable | Python, TypeScript/Node, Ruby | Semantic versioning |
| 2: preview | PHP, Elixir, Go, Java, Kotlin, C#, C FFI | May break in any release; the [C ABI rules](https://goldziher.github.io/spikard/concepts/versioning/#c-abi) still apply |
| 3: experimental | Swift, Dart, Zig, WebAssembly, Kotlin-Android | None |

No tier is in force before 1.0.0. See [Versioning and stability](https://goldziher.github.io/spikard/concepts/versioning/#binding-tiers).

## Why spikard

| Capability | Details |
|---|---|
| **Validated routes** | HTTP routing with validation of path, query, header and body values in the Rust core. |
| **Polyglot bindings** | A Rust core with 14 bindings: Python, TypeScript/Node, Ruby, PHP, Elixir, Go, Java, C#, Kotlin, Dart, Swift, Zig, WASM, and C FFI. |
| **Schema codegen** | Types and handler stubs from OpenAPI 3.0, AsyncAPI 3.0, GraphQL SDL, OpenRPC and Protobuf, in six languages. Some [generated code needs manual changes](https://goldziher.github.io/spikard/guides/code-generation/) before it runs. |
| **SQL to HTTP codegen** | Annotate SQL queries with `@http GET /path`, `@http_auth bearer:jwt`, and emit route metadata and OpenAPI specs. |
| **Tower middleware** | Compression, rate limiting, timeouts, request IDs, JWT/API-key auth, and static file serving. |
| **Lifecycle hooks** | `on_request`, `pre_validation`, `pre_handler`, `on_response` and `on_error`, in the Rust crates only today. |
| **WebSocket & SSE** | WebSocket and Server-Sent Events, in the Rust crates only today. |
| **Fixture-driven testing** | The generated e2e suites share JSON fixtures, but [not all of them exercise the real binding yet](https://github.com/Goldziher/spikard/issues/212). |
| **CLI & MCP server** | Initialize projects, generate code, validate schemas, and integrate with MCP-compatible tools. |

The [features page](https://goldziher.github.io/spikard/features/) links each feature to its test or example, and the
[comparison page](https://goldziher.github.io/spikard/comparison/) sets spikard next to FastAPI, Hono, Rails and Axum.

## Installation

Each binding ships through its native package manager.

<!-- markdownlint-disable MD013 -->

| Target  | Package                                | Install                                              |
| ------- | -------------------------------------- | ---------------------------------------------------- |
| Rust    | `spikard` on crates.io                 | `cargo add spikard`                                  |
| CLI     | `spikard-cli` on crates.io             | `cargo install spikard-cli` or `cargo binstall spikard-cli` |
| Python  | `spikard` on PyPI                      | `pip install spikard`                                |
| Node.js | `@spikard/node` on npm                 | `pnpm add @spikard/node`                          |
| WASM    | `@spikard/node-wasm` on npm            | `pnpm add @spikard/node-wasm`                     |
| Ruby    | `spikard` on RubyGems                  | `gem install spikard`                                |
| PHP     | `goldziher/spikard` on Packagist       | `composer require goldziher/spikard`                 |
| Elixir  | `spikard` on Hex                       | Add `{:spikard, "~> 0.18"}` to `mix.exs`             |
| Go      | `github.com/Goldziher/spikard`         | `go get github.com/Goldziher/spikard`                |
| Java    | `dev.spikard:spikard` on Maven Central | Maven/Gradle — see [Java README](packages/java)      |
| C#      | `Spikard` on NuGet                     | `dotnet add package Spikard`                         |
| Kotlin  | `dev.spikard:spikard` on Maven Central | Maven/Gradle — see [Kotlin README](packages/kotlin)  |
| Dart    | `spikard` on pub.dev                   | `dart pub add spikard`                               |
| Swift   | `Spikard` via SwiftPM                  | Add to `Package.swift`                               |
| Zig     | `spikard` via `build.zig.zon`          | Add to build manifest                                |
| C FFI   | `spikard-ffi` shared/static library    | [GitHub Releases](https://github.com/Goldziher/spikard/releases) |

<!-- markdownlint-enable MD013 -->

## Quick example

### Python

```python
from msgspec import Struct

from spikard import App

app = App()


class User(Struct):
    id: int
    name: str


@app.get("/users/{id:int}")
async def get_user(id: int) -> User:
    return User(id=id, name="Alice")


if __name__ == "__main__":
    app.run()  # listens on 127.0.0.1:8000
```

### TypeScript

```typescript
import { App } from "@spikard/node";

const app = new App();

app.get("/users/{id:int}", {}, async (req) => {
  return { content: { id: Number(req.params.id), name: "Alice" } };
});

app.run(); // listens on 127.0.0.1:8000
```

The [quick start](https://goldziher.github.io/spikard/getting-started/quickstart/) has the same service in Ruby, PHP and Rust.

## MCP server

The CLI ships an [MCP](https://modelcontextprotocol.io) server so a coding agent can scaffold and
generate spikard projects directly. It is enabled by default (`spikard-cli` feature `mcp`) and speaks
stdio out of the box; streamable HTTP is available via the `mcp-http` feature.

```json
{
  "mcpServers": {
    "spikard": {
      "command": "spikard",
      "args": ["mcp"]
    }
  }
}
```

Thirteen tools are exposed, covering project init, codegen from every supported spec format, the
SQL→HTTP pipeline, AsyncAPI fixture and test-app generation, schema validation, and a feature summary.
See the [MCP documentation](https://goldziher.github.io/spikard/mcp/) for the full tool list and worked flows.

## Coding agent plugins

Install the curated Spikard plugin for Claude, Codex, Cursor, Gemini, Kimi, OpenCode, Pi, Hermes, Factory, Agent Plugins and Copilot. It includes the public `skills/spikard` skill and six reference files; MCP-enabled clients connect to the installed local CLI. See the [installation guide](docs/guides/agent-plugins.md) and [plugin publishing setup](.github/PLUGIN-PUBLISHING.md).

## SQL to HTTP

Annotate a SQL query and spikard emits the route, an OpenAPI 3.1 fragment, and a typed handler stub
that calls into the generated query function:

```sql
-- @name GetUser
-- @returns :one
-- @http GET /users/{id}
-- @http_auth bearer:jwt
SELECT id, name, email FROM users WHERE id = $1;
```

Query parsing and type inference come from [scythe](https://github.com/Goldziher/scythe); spikard
reads scythe's analyzed-query IR and overlays the HTTP vocabulary on top. scythe stays
library-agnostic and owns no HTTP concepts. See the
[SQL codegen guide](https://goldziher.github.io/spikard/guides/sql-codegen/).

## Architecture

All bindings call a shared Rust core through thin language-native layers:

<details>
<summary><strong>How bindings work</strong></summary>

```text
Language bindings (Python, Node, Ruby, Go, Java, C#...)
        |
        v
FFI / NAPI / PyO3 / Magnus / runtime bridge
        |
        v
crates/spikard-http      Router, middleware, auth
crates/spikard-core      HTTP types, validation, errors
crates/spikard-codegen   OpenAPI, GraphQL, AsyncAPI, JSON-RPC
```

Bindings are generated from the Rust API surface via [alef](https://github.com/xberg-io/alef). Binding code stays thin: type conversion, error conversion, and runtime integration. Business logic, validation, middleware, and codegen all live in Rust.

</details>

<details>
<summary><strong>Specification support</strong></summary>

- **OpenAPI 3.0** — Route definitions to specs, parameter validators, Swagger/ReDoc UI
- **GraphQL** — SDL schema parsing, query execution, introspection, Handler trait integration
- **AsyncAPI 3.0** — Channel/operation extraction, message validators, WebSocket integration
- **OpenRPC** — JSON-RPC 2.0 method handlers, parameter validation, batch requests

</details>

<details>
<summary><strong>Middleware stack</strong></summary>

Compression (gzip/brotli), rate limiting, timeouts, request IDs, authentication (JWT/API key), static files. Configured via ServerConfig structs. All middleware is implemented in Rust via tower-http.

</details>

## Development

```bash
mise run setup     # Install dependencies
mise run build     # Build Rust core (debug)
mise run test      # Run Rust tests
mise run test:all  # Run all tests (Rust + bindings)
mise run e2e:all   # Generate + build + run e2e tests
mise run format    # Format all code
```

Run `mise tasks ls` for the full task catalog.

<details>
<summary><strong>Project status</strong></summary>

- Experimental and pre-1.0 — see the note at the top of this README. APIs change between releases.
- Every binding package is built from the workspace version, the one the Rust crates use. From 1.0.0, Tier 2 and
  Tier 3 bindings will publish it as a pre-release. See
  [Versioning and stability](https://goldziher.github.io/spikard/concepts/versioning/) for the tiers.
- The [roadmap](https://goldziher.github.io/spikard/roadmap/) lists what 1.0.0 will contain and what comes after it.
- The generated e2e suites share one set of fixtures, but not all of them exercise the real binding yet
  ([#212](https://github.com/Goldziher/spikard/issues/212)).
- See [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines on modifying generated bindings.

</details>

## License

MIT License — see [LICENSE](LICENSE) for details.
