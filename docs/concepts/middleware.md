# Middleware & Extensions

Middleware runs in Rust. The bindings turn on a fixed set of middleware for each route, and the Rust crate also accepts lifecycle hooks and custom code.

## Request pipeline

Each request passes through the same steps in the same order. The source of the route makes no difference: a handler, a static file, a documentation page, the JSON-RPC endpoint, a Server-Sent Events or WebSocket route, or an Axum router that you attach.

1. **Panic shield**. A panic in a later step becomes a `500` problem.
2. **Request ID**.
3. **CORS**. A preflight request ends here. Every later rejection has the CORS headers of its route.
4. **Timeout**. It limits the time until the response headers, not the length of a stream.
5. **Body limit**.
6. **Rate limit**.
7. **`on_request` hooks**.
8. **Authentication**, then authorization.
9. **Compression**. A compressed request body is decompressed under the body limit, and the response is compressed.
10. **Body read**. The content type decides how the body is parsed.
11. **Validation**. The `pre_validation` hooks run first, then the validation of the body and the parameters, then the `pre_handler` hooks.
12. **Handler**. Its dependencies are resolved first.
13. **Response**. The response is validated, then the `on_response` hooks run.

A step that rejects a request ends it: the later steps do not run. The `on_error` hooks run when a step from 7 on fails.

An unknown path passes through the steps too. When the server requires credentials, a request without them gets `401`, not `404`.

## Server and route settings

The settings of `ServerConfig` apply to every route. A setting on a route replaces the one of the server and does not add to it. For example, a route with a limit of 100 requests per second accepts 100, also when the limit of the server is 10.

### Per-route options

A route can set these options. The Python, Ruby and PHP `App` classes accept them, and the Rust `RouteBuilder` has a method for each. The TypeScript `App` does not accept them.

- CORS and compression
- Request body limit and request timeout
- Rate limit
- Request ID
- JWT authentication, API key authentication, and authorization
- Lifecycle hooks and an OpenRPC document

The option names follow each language: `rate_limit` in Python, Ruby and Rust, `rateLimit` in PHP. See [Middleware](../guides/middleware.md) for examples.

Middleware does not pass values to a handler in the bindings. A handler receives the request data that its language defines, as [Requests & Responses](../guides/requests.md) shows.

### Public routes

When `ServerConfig` has `jwt_auth` or `api_key_auth`, every route requires those credentials, documentation pages and static files included. List the exceptions in `public_routes`:

- `/health` or `/orders/{id}` is one route, written as you registered it.
- `/docs/*` is every route below `/docs/`, but not `/docs` itself.

A route that has authentication or authorization of its own still requires it. An entry that matches no route is an error when the server is built. The routes of an attached Axum router cannot be listed.

## Lifecycle hooks in Rust

Register a hook on `App` with `on_request`, `pre_validation`, `pre_handler`, `on_response` or `on_error`.

- A hook runs on every route. Hooks of one phase run in the order of registration.
- The `lifecycle_hooks` option of a route does not select hooks. It names hooks that the route relies on, and a name that is not registered for its phase is an error when the server is built.
- A request hook can change the request, and the handler sees the change. It can also answer the request itself: the later request phases and the handler do not run, and the `on_response` hooks do.
- An `on_request` hook runs before the body is read, so `RequestData::json` returns an error there. Use `pre_validation` to look at the body.
- A body that fails validation runs the `pre_validation` hooks and not the `pre_handler` hooks.

## Custom Tower layers in Rust

`App::into_router()` returns an Axum router. You can add Tower layers to it, but they and the routes that you add there are outside the pipeline: no authentication, limit or hook applies to them. Attach a router with `App::attach_axum_router` instead, so that the settings of the server apply to its routes.

[ADR 0028](../adr/0028-define-the-request-pipeline-order.md) records the reasons for the order.
