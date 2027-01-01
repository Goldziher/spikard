# Comparison

This page sets Spikard next to four other frameworks for HTTP APIs: FastAPI, Hono, Rails in API mode
and Axum.

!!! warning "Spikard is experimental and pre-1.0"

    Its APIs change between releases, and it is not yet recommended for production. If you need a framework for a
    production service today, choose another one.

## When Spikard fits

Spikard is worth a try when both of these are true:

- You write services in more than one language and want one runtime to behave the same way in all of them.
- You start from a contract, and want the types and handler stubs generated from it.

It does not fit when one of these is true:

- You write services in one language only. A framework made for that language fits it more closely.
- You need WebSocket, Server-Sent Events, or lifecycle hooks outside Rust, or dependency injection outside Rust and Python. No binding has these yet
  ([#213](https://github.com/Goldziher/spikard/issues/213)).
- You need generated code that runs without changes. Several generators cannot do that yet: see the
  [code generation guide](guides/code-generation.md).

The Spikard HTTP server is [built on Axum](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/Cargo.toml).
If you write only Rust and do not need the generators, use Axum directly.

## Features

Each statement about another framework links to the page of its documentation or source that supports it. We read those
pages on 25 December 2026, and the links are fixed to the version we read. The Axum links show its development branch,
which can differ from the latest release.

A dash means that we make no statement, because the pages we read did not give us an answer. It does not mean that the
framework lacks the feature.

<!-- markdownlint-disable MD013 -->

| | Spikard | FastAPI | Hono | Rails (API mode) | Axum |
| --- | --- | --- | --- | --- | --- |
| **Languages** | A Rust core and [14 bindings](features.md#language-bindings) | Python ([README](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/README.md)) | JavaScript and TypeScript, on many runtimes ([overview](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/docs/index.md)) | Ruby ([API guide](https://github.com/rails/rails/blob/24b33779f469e9271d594c8460f24876a6f910c1/guides/source/api_app.md)) | Rust, on Tokio and hyper ([crate docs](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/axum/src/lib.rs)) |
| **OpenAPI** | Types and handler stubs [from an OpenAPI 3.0 or 3.1 file](guides/code-generation.md), and for Rust, Python, TypeScript and Ruby also routes, a client and tests; the Rust server can also [publish a document](features.md#rust-http-runtime) | Publishes an OpenAPI 3.1 document made from the code ([guide](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/docs/en/docs/advanced/generate-clients.md)) | Publishes a document made from Zod schemas, with the `@hono/zod-openapi` package ([example](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/examples/zod-openapi.md)) | — | — |
| **Request validation** | JSON Schema in the Rust core, from the [types of the handler](guides/validation.md) | Python types, through Pydantic ([features](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/docs/en/docs/features.md)) | A thin validator; the guide recommends a third-party library such as Zod ([guide](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/docs/guides/validation.md)) | On the model, before a record is saved ([guide](https://github.com/rails/rails/blob/24b33779f469e9271d594c8460f24876a6f910c1/guides/source/active_record_validations.md)) | Extractors parse the request into types ([crate docs](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/axum/src/lib.rs)); an example adds rules with the `validator` crate ([example](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/examples/validator/src/main.rs)) |
| **WebSocket** | [Rust crates only](features.md#streaming) | Yes, with the `websockets` package ([guide](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/docs/en/docs/advanced/websockets.md)) | Yes, with an adapter for Cloudflare Workers, Deno, Bun or Node.js ([helper](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/docs/helpers/websocket.md)) | Yes, through Action Cable ([guide](https://github.com/rails/rails/blob/24b33779f469e9271d594c8460f24876a6f910c1/guides/source/action_cable_overview.md)) | Yes ([module docs](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/axum/src/extract/ws.rs)) |
| **Server-Sent Events** | [Rust crates only](features.md#streaming) | Yes, since 0.135.0 ([guide](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/docs/en/docs/tutorial/server-sent-events.md)) | Yes, with `streamSSE()` ([helper](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/docs/helpers/streaming.md)) | Yes, through `ActionController::Live` ([guide](https://github.com/rails/rails/blob/24b33779f469e9271d594c8460f24876a6f910c1/guides/source/action_controller_advanced_topics.md)) | Yes ([module docs](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/axum/src/response/sse.rs)) |
| **Test tools** | [Rust test client](guides/testing.md), for Rust only | `TestClient` ([guide](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/docs/en/docs/tutorial/testing.md)) | `app.request()` ([guide](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/docs/guides/testing.md)) | Integration tests ([guide](https://github.com/rails/rails/blob/24b33779f469e9271d594c8460f24876a6f910c1/guides/source/testing.md)) | Tower's `oneshot` ([example](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/examples/testing/src/main.rs)) |
| **Tools for coding agents** | A [development MCP server](mcp.md) that runs the generators | — | New projects include an `AGENTS.md` file and the Hono CLI ([overview](https://github.com/honojs/website/blob/b6a9c2209b849cf4ce7a79df7ac1d5ad1313f023/docs/index.md)) | — | — |
| **Database and jobs** | [Background tasks](features.md#rust-http-runtime) in the Rust crates; the rest is [planned after 1.0.0](roadmap.md#after-100) | Background tasks in the server process, and integration with the database library that you choose ([features](https://github.com/fastapi/fastapi/blob/45338c43afa54da0955e9522251b4e15c7a54bb8/docs/en/docs/features.md)) | — | Active Record and Active Job ([API guide](https://github.com/rails/rails/blob/24b33779f469e9271d594c8460f24876a6f910c1/guides/source/api_app.md)) | Handlers share a database pool that you create, through state ([crate docs](https://github.com/tokio-rs/axum/blob/6627d33b94464b7393b243dc6ed6d928e4a2e4e7/axum/src/lib.rs)) |

<!-- markdownlint-enable MD013 -->

[Features](features.md) links each Spikard feature to its test or example.

## Performance

This page has no performance numbers. [Benchmarks](benchmarks.md) is the page for the results of Spikard, which compare its
bindings with its Rust core, and the [methodology](benchmarks-methodology.md) says how they are measured. There is no measured
comparison with other frameworks yet; [#424](https://github.com/Goldziher/spikard/issues/424) tracks it.

## Corrections

If a statement about your framework is wrong or out of date, please
[open an issue](https://github.com/Goldziher/spikard/issues) with a link to the correct source.
