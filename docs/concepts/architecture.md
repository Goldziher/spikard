# Architecture

Spikard splits concerns between a Rust core and language-specific bindings so teams can mix runtimes without re-implementing the platform.

## Layers

- **Rust core** – `crates/spikard-core` (types and traits), `crates/spikard-http` (routing, middleware, request parsing, streaming, and error handling).
- **Binding crates** – `crates/spikard-py`, `crates/spikard-node`, `crates/spikard-ruby`, `crates/spikard-php`, `crates/spikard-elixir` – expose idiomatic APIs per language while delegating execution to the Rust runtime.
- **CLI** – `crates/spikard-cli` – scaffolds projects and runs the code generators. It does not serve applications.
- **Codegen** – `crates/spikard-codegen` – generates DTOs/handlers and fixture-driven tests from OpenAPI/AsyncAPI contracts. Also: `alef` tool generates per-language bindings.

## Design Principles

- **One runtime, many languages** – identical semantics for routing, validation, middleware, and streaming regardless of binding.
- **Contract-first** – JSON Schema and generated DTOs keep request/response shapes consistent across bindings.
- **Performance with safety** – Tokio/Axum base, zero-copy where possible, and strict validation before handler invocation.
- **Extensibility** – middleware hooks and plugin points allow cross-cutting behavior without forked frameworks.

## Data Flow

1. **Inbound request** hits the Rust HTTP server.
2. **Routing and middleware** run in Rust, enforcing auth, limits, and timeouts.
3. **Validation** checks parameters and the request body against the schemas of the route.
4. **Binding bridge** converts the request into the language-native representation (for example, typed arguments in Python).
5. **Handler execution** returns a value that is converted back into an HTTP response. HTTP responses are not checked against a schema.

See [ADR 0001](../adr/0001-architecture-and-principles.md) for the original rationale and [Python Binding Architecture](../python/architecture.md) for a deep dive into the PyO3 path.

## High-level flow

--8<-- "concepts/architecture-diagram.md"
