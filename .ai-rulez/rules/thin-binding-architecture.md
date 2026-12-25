---
type: Decision
title: Thin Binding Architecture
x-ai-rulez:
  kind: rule
  id: thin-binding-architecture
  metadata:
    priority: critical
---

# Thin Binding Architecture

All business logic, validation, middleware and routing lives in the Rust crates. alef generates the bindings from the Rust API and `alef.toml`; they convert types and forward calls.

## Binding tiers

The 14 bindings are not equals. [ADR 0026](https://github.com/Goldziher/spikard/blob/main/docs/adr/0026-tier-the-language-bindings-for-v1-0-0.md) sets their guarantee, which starts with the 1.0.0 release:

| Tier | Bindings | Guarantee at 1.0.0 |
| --- | --- | --- |
| 1, stable | Python, TypeScript/Node, Ruby | Full feature set, semver |
| 2, preview | PHP, Elixir, Go, Java, Kotlin, C#, C FFI | Core feature set, may break in any release |
| 3, experimental | Swift, Dart, Zig, WebAssembly | What the generator emits, no guarantee |

The Kotlin-Android package is Tier 3. WebAssembly and Kotlin-Android provide codecs, validation and configuration, not a server.

Today every server binding registers HTTP routes with a JSON handler and per-route configuration. `alef.toml` excludes the lifecycle hook, dependency injection, SSE producer and WebSocket handler types from the bindings, so do not describe those features as available outside Rust.

## Bindings do

- Convert Rust types and errors to host types and exceptions.
- Expose idiomatic configuration.
- Integrate with the host's async runtime.

## Bindings must not

- Duplicate validation, routing or business rules.
- Re-implement middleware.

## Workspace layering

- `crates/spikard-core/`: shared types, validation, problem details, dependency injection.
- `crates/spikard-http/`: server, middleware, handler trait, auth.
- `crates/spikard-graphql/`: GraphQL schema, executor and routes.
- `crates/spikard-codegen/`, `crates/spikard-cli/`: code generation, CLI and development MCP server.
- `crates/spikard/`: public facade crate.
- `crates/spikard-{py,node,php,wasm,ffi,jni}/`: generated binding crates.
- `packages/ruby/ext/spikard_rb/`, `packages/elixir/native/spikard_nif/`, `packages/dart/rust/`, `packages/swift/rust/`: native crates that live inside their package.
- `packages/`: language packages and their tests.
- `crates/spikard-alef/`, `crates/spikard-alef-ext/`, `crates/spikard-e2e-http/`: the alef runner and the Spikard extensions to it.
