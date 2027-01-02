---
type: Decision
title: Tower Middleware And Lifecycle
x-ai-rulez:
  kind: rule
  id: tower-middleware-and-lifecycle
  metadata:
    priority: high
---

# Tower Middleware and Lifecycle Hooks

All middleware is Rust, built on tower-http. Bindings expose typed configuration only.

## Middleware

Compression (gzip, brotli), rate limiting (`RateLimitLayer`, built on governor), timeouts, request IDs, JWT and API key authentication, CORS, body limits and static files. `ServerConfig` holds the server-wide settings; a route can carry its own.

## Request pipeline

ADR 0028 fixes one order for v1.0.0, applied once after every route is registered: panic shield, request ID, CORS, timeout, body limit, rate limit, `on_request`, authentication and authorization, decompression and compression, body read, `pre_validation`, validation, `pre_handler`, dependency resolution, handler, response validation, `on_response`.

The server follows that order. `server/stack.rs` assembles the outer steps and `server/pipeline.rs` runs the ones around the handler; `tests/pipeline_order.rs` checks the order. Add a step there, never around a single route.

## Lifecycle hooks

- `on_request`, `pre_validation` and `pre_handler` run in that order before the handler, `on_response` after it. `on_error` runs only on a failure.
- A request hook returns `HookOutcome::Continue` or `HookOutcome::Respond`, a response hook the response.
- A hook runs on every route. `lifecycle_hooks` on a route only names hooks that the route relies on.
- No registered hooks means no hook work on the request path.
- Hooks are a Rust API; no binding exposes them yet.

## Security

- JWT validation checks algorithm, audience, issuer and expiration.
- Authentication is configured server-wide or per route; authorization is per route.
- Missing or invalid credentials answer 401, insufficient permissions 403, both as problem details.
- Headers, query, path and cookies are validated before the handler runs.
- CORS behaviour is covered by `fixtures/cors.json` and `fixtures/pending/_cors.json`.
