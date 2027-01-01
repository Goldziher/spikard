# Features

This page lists what works today. Every item links to a test, an example or a reference entry. The
[roadmap](roadmap.md) holds planned work, and [Versioning and stability](concepts/versioning.md) states what a
version promises.

The lists are written by hand. The [support matrix](reference/support-matrix.md) is generated: it shows what each binding
exports and which fixtures its test suite passes.

## Rust HTTP runtime

These features are in the Rust crates. A binding has them only where
[Language bindings](#language-bindings) says so.

- Routing for every HTTP method, with path parameters: [method router test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/server_method_router_additional_behavior.rs)
- Extraction of path, query, header, cookie and body values: [request extraction test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/request_extraction_full.rs)
- Validation of parameters and JSON bodies: [parameter test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-core/tests/parameters_full.rs), [validation test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-core/tests/validation_coverage.rs)
- Validation of JSON responses against the response schema of the route, off by default: [response validation test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/response_validation.rs), [modes](concepts/validation.md#response-validation)
- RFC 9457 problem responses: [error reference](reference/errors.md), [error mapper test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-core/tests/error_mapper.rs)
- Dependency injection with values and factories: [injection test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/di_integration.rs), [guide](guides/dependency-injection.md)
- Lifecycle hooks that run on every route: [hook test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_lifecycle_hooks.rs)
- Background tasks that run after the response: [background test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_background_tasks.rs)
- Liveness and readiness endpoints for an orchestrator, off by default. `ServerConfig::health` turns them on at `/livez` and `/readyz`, or at paths of your choice, and a client needs no credentials for them. Readiness answers 503 after the server was told to stop, and when a check that you registered with `App::readiness_check` fails: [health test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/health.rs)
- A `tracing` span for every request, with spans for its steps below it: [request span test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/request_span.rs), [span tree test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/span_tree.rs), [guide](guides/configuration.md#request-spans)
- W3C trace context from the headers `traceparent` and `tracestate`: [trace context test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/trace_context.rs), [guide](guides/configuration.md#trace-context)
- Metrics through the `metrics` facade, once the application installs a recorder: [metrics test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/request_metrics.rs), [guide](guides/configuration.md#metrics)
- OpenAPI document with Swagger UI and ReDoc pages: [document test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/server_openapi_jsonrpc_static.rs)
- In-process test client: [test client test](https://github.com/Goldziher/spikard/blob/main/crates/spikard/tests/test_client_from_app.rs), [guide](guides/testing.md)

### Middleware and authentication

- Compression: [compression test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_compression.rs)
- Rate limits: [rate limit test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_rate_limit.rs)
- Timeouts and body size limits: [limit test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_body_limit_and_timeout.rs)
- Request IDs: [request ID test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_request_id.rs)
- CORS: [CORS test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_cors_simple_request.rs)
- Static files: [static file test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/server_openapi_jsonrpc_static.rs)
- JWT and API key authentication: [auth test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_jwt_and_api_key_auth.rs)
- Role checks on JWT claims: [authorization test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/route_authorization.rs)

### Streaming

- WebSocket handlers that send and receive at any time: [WebSocket test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/websocket_full_behavior.rs), [example](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/examples/websocket-chat.rs)
- Server-Sent Events from an event producer: [SSE test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/sse_full_behavior.rs), [example](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/examples/sse-notifications.rs)

Each connection has a handler or a producer of its own, which a factory creates from the request.

### Previews

- GraphQL queries over GET and POST, and mutations over POST, in the Rust crates only: [GraphQL test](https://github.com/Goldziher/spikard/blob/main/crates/spikard/tests/graphql_route.rs), [guide](guides/graphql.md)
- gRPC services with unary and streaming methods, in the Rust crates only, behind the Cargo feature `unstable-grpc`: [gRPC test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/grpc_server_integration.rs), [guide](guides/grpc-getting-started.md)

## Language bindings

Spikard has a Rust core and 14 language bindings. [ADR 0026](adr/0026-tier-the-language-bindings-for-v1-0-0.md) sorts
them into three tiers.

These bindings start a server and register routes with JSON handlers:

- Python: [example app](https://github.com/Goldziher/spikard/blob/main/e2e/ergonomic/python/server.py), [reference](reference/api-python.md)
- TypeScript/Node: [example app](https://github.com/Goldziher/spikard/blob/main/e2e/ergonomic/node/server.mjs), [reference](reference/api-typescript.md)
- Ruby: [example app](https://github.com/Goldziher/spikard/blob/main/e2e/ergonomic/ruby/server.rb), [reference](reference/api-ruby.md)
- PHP: [example](guides/deployment.md#local-run-options), [reference](reference/api-php.md)
- Elixir: [harness app](https://github.com/Goldziher/spikard/blob/main/e2e/elixir/app_harness.exs), [reference](reference/api-elixir.md)
- Go: [harness app](https://github.com/Goldziher/spikard/blob/main/e2e/go/cmd/harness/main.go), [reference](reference/api-go.md)
- Java: [harness app](https://github.com/Goldziher/spikard/blob/main/e2e/java/src/test/java/dev/spikard/e2e/HarnessMain.java), [reference](reference/api-java.md)
- Kotlin, an extension of the Java artifact with `suspend` handlers: [server test](https://github.com/Goldziher/spikard/blob/main/packages/kotlin/src/test/kotlin/dev/spikard/RoutesTest.kt)

Some of them also have one of these features, with an example or a description in a guide:

- Validation of JSON bodies against a declared type, in Python, TypeScript/Node, Ruby and PHP: [guide](guides/validation.md)
- Per-route middleware options, in Python, Ruby, PHP and Go: [guide](guides/middleware.md)

C# has an `App` class, but no test or example starts a server with it: [reference](reference/api-csharp.md).

CI has jobs that test the programs in `examples/` for Rust, Python, TypeScript, Ruby, PHP and Elixir, but
[some of these programs do not work yet](guides/examples.md). CI does not run the example apps in `e2e/ergonomic/`, and
the generated e2e suites do not yet show that every binding works
([#212](https://github.com/Goldziher/spikard/issues/212)).

These bindings are experimental:

- Swift: [harness app](https://github.com/Goldziher/spikard/blob/main/e2e/swift_e2e), [reference](reference/api-swift.md)
- Dart: [reference](reference/api-dart.md)
- Zig: [reference](reference/api-zig.md)
- WebAssembly, which has no server: [reference](reference/api-wasm.md)

The Kotlin-Android package has codecs, validation and configuration, and no server.

The fourteenth binding is the C FFI, which several of the others use: [header](https://github.com/Goldziher/spikard/blob/main/crates/spikard-ffi/include/spikard.h),
[reference](reference/api-c.md).

No binding exposes WebSocket, Server-Sent Events, lifecycle hooks or an HTTP test client. Only Python exposes dependency injection.
[#213](https://github.com/Goldziher/spikard/issues/213) tracks them for the Tier 1 bindings.

## Command line

- Project scaffolds for Python, TypeScript, Rust, Ruby, PHP and Elixir: [scaffold test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/init_integration.rs), [usage](cli/usage.md)
- Types and handler stubs from OpenAPI 3.0 and 3.1, and for Rust, Python, TypeScript and Ruby also routes, a client and tests: [OpenAPI test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/cli_codegen_smoke.rs), [guide](guides/code-generation.md)
- Types and handler stubs from AsyncAPI 3.0: [AsyncAPI test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/codegen_engine_behavior.rs)
- Types and handler stubs from OpenRPC: [OpenRPC test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/openrpc_codegen_behavior.rs)
- Types and resolver stubs from GraphQL SDL: [GraphQL test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/graphql_codegen_integration.rs)
- Types and service stubs from Protobuf: [Protobuf test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/cli_more_commands_smoke.rs)
- Route metadata and an OpenAPI 3.1 document from annotated SQL: [guide](guides/sql-codegen.md)
- MCP server for coding agents, over stdio by default: [MCP test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-cli/tests/cli_mcp_smoke.rs), [reference](mcp.md)

The tests check the generated text and files, not that each generated project runs. Generated Python modules need
[a manual fix](guides/code-generation.md#integration-example) before they import.
[#320](https://github.com/Goldziher/spikard/issues/320) tracks the rebuild of the generators.
