# Middleware & Extensions

Middleware runs in Rust. The bindings turn on a fixed set of middleware for each route, and the Rust crate also accepts custom code.

## Per-route options

A route can set these options. The Python, Ruby and PHP `App` classes and the Go `TypedApp` accept them, and the Rust `RouteBuilder` has a method for each. The TypeScript `App` does not accept them.

- CORS and compression
- Request body limit and request timeout
- Rate limit
- Request ID
- JWT authentication, API key authentication, and authorization
- An OpenRPC document, which `GET /openrpc.json` serves when JSON-RPC is on

The option names follow each language: `rate_limit` in Python, Ruby and Rust, `rateLimit` in PHP. In Go, pass option functions such as `WithRateLimit` or `WithCors` after the handler. See [Middleware](../guides/middleware.md) for examples.

Middleware does not pass values to a handler in the bindings. A handler receives the request data that its language defines, as [Requests & Responses](../guides/requests.md) shows.

## Custom middleware in Rust

- Register lifecycle hooks on `App` with `on_request`, `pre_validation`, `pre_handler`, `on_response` and `on_error`. A request hook can answer the request itself.
- Call `App::into_router()` and add Tower layers to the Axum router that it returns.

[ADR 0028](../adr/0028-define-the-request-pipeline-order.md) sets the order of middleware and hooks for 1.0.0. The server does not follow that order yet.
