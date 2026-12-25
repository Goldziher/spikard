# Python Binding Architecture

This page describes how a request reaches a Python handler. **Rust drives, Python handles**: Rust runs the HTTP server,
routing, middleware and validation, and Python runs your handlers.

## Layers

```text
Your handlers
    |
packages/python/spikard/app.py            App: reads type hints, builds schemas, collects routes, starts the server
    |
packages/python/spikard/_internal/runtime.py  the event loop of the application
    |
crates/spikard-py/src/service_configured.rs  PyO3 bridge: calls Python from Rust
    |
crates/spikard, crates/spikard-http       Axum server on the Tokio runtime
```

## Registration

`@app.get(...)` and the other decorators call `App.add_route`, which does three things:

1. Reads the type hints of the handler, and decides which argument comes from the path, query, headers, cookies or body
2. Builds JSON Schemas for the parameters and the body, which the Rust core uses to validate requests
3. Wraps the handler in an adapter, a plain function that takes one request dictionary and returns a response dictionary

A handler can declare a body on POST, PUT, PATCH and DELETE. On any other method `add_route` raises a `ValueError`.

## Server configuration

`App.run()` sends the `ServerConfig` to Rust as JSON and leaves out every field that is `None`, so the Rust default
applies to it.

- A value of the wrong type or out of range raises a `ValueError` with the name of the field.
- A configuration that the server cannot be built with, or cannot listen on, raises a `RuntimeError`. `host` must be an
  IP address: `localhost` raises this error.
- `App.into_router()` also raises a `RuntimeError` when `background_tasks.enabled` is set.

## Request flow

```text
HTTP request
    |
Axum router, middleware, validation       (Tokio, never takes the GIL)
    |
    +-- async def handler:  dispatcher thread -> task on the event loop of the application
    +-- def handler:        worker thread, at most sync_workers at a time
    |
json.loads(request) -> adapter -> json.dumps(response)
    |
HTTP response
```

## Concurrency

`App.run()` starts one asyncio event loop in a thread named `spikard-loop`. The callbacks registered with
`@app.on_startup` run on that loop, one after the other, before the server listens. Every `async def` handler then runs
on it as a task. An asyncio object that a startup callback creates, for example a queue or a database pool, therefore
works in every async handler.

- `app.loop` is the loop. It exists only while `run()` runs; at any other time the property raises a `RuntimeError`.
- An exception from a startup callback ends `run()`, and the server does not start. The server configuration is checked
  after the callbacks.
- All async handlers share the loop, so blocking code in one of them stops the others. Use a `def` handler for blocking
  code.
- `sys.exit()` in a handler fails only its own request. In a task that you create on the loop yourself, for example in a
  startup callback, it ends the loop. The process then gets SIGTERM, and `run()` raises the exception after the server
  has stopped.
- An exception in a handler gives a 500 response with a fixed problem document. The logger `spikard.app` reports it.
- A waiting async handler holds no thread. When its request times out or the client disconnects, its task is cancelled.
- `def` handlers run on worker threads. `App(sync_workers=16)` sets how many run at the same time; more requests wait.
  The default is the number of CPUs plus 4, and at most 32. A `def` handler that has started always runs to its end.

One thread, `spikard-dispatch`, hands calls from Rust to the loop. It passes all waiting calls in one step, so the Tokio
threads do not compete for the GIL.

## Request and response data

The bridge passes data as JSON text: `serde_json` writes the request, `json.loads` reads it, and the reverse happens for
the response. The adapter then converts the body to the annotated type, for example a `msgspec.Struct`.

## Code references

- **Application class**: `packages/python/spikard/app.py`
- **Event loop**: `packages/python/spikard/_internal/runtime.py`
- **Parameter markers** (`Body`, `Query`, `Path`, `Header`, `Cookie`): `packages/python/spikard/params.py`
- **Configuration classes**: `packages/python/spikard/options.py`
- **Rust bridge**: `crates/spikard-py/src/service_configured.rs`

alef generates these files from the Rust API, so change their source instead. See [Contributing](../contributing.md).

The binding has no API for lifecycle hooks, dependency injection, WebSocket or Server-Sent Events.
[#213](https://github.com/Goldziher/spikard/issues/213) tracks them.

## Related documentation

- [ADR 0003: Validation and Fixtures](../adr/0003-validation-and-fixtures.md)
- [ADR 0028: Request pipeline order](../adr/0028-define-the-request-pipeline-order.md), the design for 1.0.0
