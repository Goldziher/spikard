# Features

Spikard delivers the same runtime and developer experience across languages while letting you choose the binding that best fits your stack.

## Core Runtime

- Rust HTTP server built on Axum/Tokio with a pluggable middleware pipeline
- Shared request/response model with structured path/query/header/cookie parsing
- Built-in JSON Schema validation for request bodies and parameters
- First-class streaming: WebSockets, SSE, and long-running tasks
- Strong typing across bindings (msgspec/Pydantic, Zod, RBS, serde)

## Polyglot Bindings

Rust is the core. 14 language bindings share its runtime:

- **Python** via PyO3 with async event-loop orchestration and msgspec validation
- **TypeScript/Node** via NAPI-RS with Zod-powered schemas
- **Ruby** via magnus with Ruby-friendly routing and middleware hooks
- **PHP** via ext-php-rs with native OOP API and async support
- **Elixir** via Rustler with OTP process integration
- **Go** via cgo
- **Java** through the foreign function and memory API (Panama), JDK 25 or later
- **C#** via P/Invoke with .NET async/await support
- **Kotlin** through coroutine extensions of the Java artifact, plus an Android package with codecs, validation and
  configuration but no server
- **Dart** via FFI with Flutter compatibility
- **Swift** via C FFI with SwiftPM integration
- **Zig** via C ABI linking
- **C** via native FFI headers
- **WebAssembly** for client-side type stubs and serialization

## Developer Experience

- CLI (`spikard-cli`) to scaffold projects and generate DTOs and handlers from OpenAPI, AsyncAPI, OpenRPC, and Protobuf schemas
- mise tasks for installing deps, building bindings, and serving docs
- Extensive fixture-driven tests to keep language parity

## Deployment

- Run a Rust application as one compiled binary
- Container-friendly with predictable ports and health checks
- Configuration in code (see [Configuration](guides/configuration.md))
