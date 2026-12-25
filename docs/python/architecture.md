# Python Binding Architecture

This page describes how a request reaches a Python handler. **Rust drives, Python handles**: Rust runs the HTTP server,
routing, middleware and validation, and Python runs your handlers.

## Layers

```text
Your handlers
    |
packages/python/spikard/app.py            App: reads type hints, builds schemas, starts the server
    |
packages/python/spikard/service.py        low-level App: collects routes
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

## Server configuration

`App.run()` sends the `ServerConfig` to Rust as JSON and leaves out every field that is `None`, so the Rust default
applies to it. The low-level `App` in `spikard.service` starts the server with the default configuration.

- A value of the wrong type or out of range raises a `ValueError` with the name of the field.
- A configuration that the server cannot be built with, or cannot listen on, raises a `RuntimeError`. `host` must be an
  IP address: `localhost` raises this error.
- `App.into_router()` also raises a `RuntimeError` when `background_tasks.enabled` is set.

## Request flow

```text
HTTP request
    |
Axum router, middleware, validation       (Tokio)
    |
tokio::task::spawn_blocking               (blocking worker thread, holds the GIL)
    |
json.loads(request) -> adapter            (converts values to the types of the handler)
    |
    +-- def handler:        called on the worker thread
    +-- async def handler:  run on the shared event loop; the worker thread waits
    |
json.dumps(response)
    |
HTTP response
```

## Async handlers

One background thread named `spikard-handler-loop` runs one asyncio event loop for the whole process. `App` starts it at
the first call to an `async def` handler. `_run_coroutine` submits the coroutine to that loop with
`asyncio.run_coroutine_threadsafe` and waits for the result, which releases the GIL.

This has two effects on your code:

- All `async def` handlers share one event loop, so blocking code in one of them stops the others. Use a `def` handler
  for blocking code.
- Each request holds a Tokio blocking thread until its handler returns, also when the handler is async.

The Rust bridge can also await a coroutine through `pyo3_async_runtimes`. The public `App` does not use that path,
because it always registers a plain function.

## Request and response data

The bridge passes data as JSON text: `serde_json` writes the request, `json.loads` reads it, and the reverse happens for
the response. The adapter then converts the body to the annotated type, for example a `msgspec.Struct`.

## Code references

- **Application class**: `packages/python/spikard/app.py`
- **Low-level application**: `packages/python/spikard/service.py`
- **Parameter markers** (`Body`, `Query`, `Path`, `Header`, `Cookie`): `packages/python/spikard/params.py`
- **Configuration classes**: `packages/python/spikard/options.py`
- **Rust bridge**: `crates/spikard-py/src/service_configured.rs`

alef generates these files from the Rust API, so change their source instead. See [Contributing](../contributing.md).

The binding has no API for lifecycle hooks, dependency injection, WebSocket or Server-Sent Events.
[#213](https://github.com/Goldziher/spikard/issues/213) tracks them.

## Related documentation

- [ADR 0003: Validation and Fixtures](../adr/0003-validation-and-fixtures.md)
- [ADR 0028: Request pipeline order](../adr/0028-define-the-request-pipeline-order.md), the design for 1.0.0
