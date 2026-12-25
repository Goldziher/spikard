---
type: Concept
title: Http Framework
x-ai-rulez:
  kind: domain
  id: http-framework
---

# HTTP Framework

`crates/spikard-http` is an axum server with a tower-http middleware stack.

## Key files

- `src/lib.rs`: `ServerConfig` and its builder.
- `src/router_builder.rs`: `RouterBuilder`, which puts every route in the route table with its policy.
- `src/server/stack.rs`: the only file that adds layers, in the order of ADR 0028.
- `src/server/route_table.rs`, `src/server/policy.rs`: the routes and their resolved settings.
- `src/server/layers/`: steps 1 to 9 of the pipeline.
- `src/server/mod.rs`: `Server`, which serves the router.
- `src/server/request_extraction.rs`: headers and cookies as maps.
- `src/server/body_step.rs`: reads and parses the body.
- `src/server/pipeline.rs`: hooks, validation, dependencies and the handler call.
- `src/handler_trait.rs`: `Handler` and `RequestData`.
- `src/auth.rs`, `src/cors.rs`: JWT and API key authentication, authorization, CORS.
- `src/openapi/`, `src/jsonrpc/`, `src/grpc/`, `src/sse.rs`, `src/websocket.rs`: documents and protocols.

## Configuration

`ServerConfig` covers host and port, request IDs, body limit, timeout, compression, rate limit, JWT and API key auth, static files, graceful shutdown, the OpenAPI, AsyncAPI and JSON-RPC endpoints, lifecycle hooks, background tasks and, with the `di` feature, a dependency container. Per-route settings travel in the route metadata. A gRPC service has its own `GrpcConfig`, behind the feature `unstable-grpc`.

## Request pipeline

The layer order in `src/server/mod.rs` is the current behaviour. ADR 0028 (proposed) defines the v1.0.0 order and the two-phase router build. ADR 0030 (proposed) sets the secure defaults.

## Tests

Integration tests are in `crates/spikard-http/tests/`: middleware (`middleware_stack_integration.rs`, `server_middleware_behavior.rs`), auth (`auth_integration.rs`, `route_authorization.rs`), CORS (`server_cors_preflight.rs`), hooks (`route_lifecycle_hooks.rs`), SSE and WebSocket (`sse_behavior.rs`, `websocket_behavior.rs`). `tests/common/test_builders.rs` has the shared builders.
