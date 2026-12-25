# Middleware & Extensions

Middleware runs in Rust. The bindings turn on a fixed set of middleware for each route, and the Rust crate also accepts custom code.

## Per-route options

A route can set these options. The Python, Ruby and PHP `App` classes accept them, and the Rust `RouteBuilder` has a method for each. The TypeScript `App` does not accept them.

- CORS and compression
- Request body limit and request timeout
- Rate limit
- Request ID
- JWT authentication, API key authentication, and authorization
- Lifecycle hooks and an OpenRPC document

The option names follow each language: `rate_limit` in Python, Ruby and Rust, `rateLimit` in PHP. See [Middleware](../guides/middleware.md) for examples.

Middleware does not pass values to a handler in the bindings. A handler receives the request data that its language defines, as [Requests & Responses](../guides/requests.md) shows.

## Custom middleware in Rust

- Register lifecycle hooks on `App` with `on_request`, `pre_validation`, `pre_handler`, `on_response` and `on_error`. A request hook can answer the request itself.
- Call `App::into_router()` and add Tower layers to the Axum router that it returns.

The runtime/middleware split is described in [ADR 0002](../adr/0002-runtime-and-middleware.md), and the hooks in [ADR 0005](../adr/0005-lifecycle-hooks.md).
