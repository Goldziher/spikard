# Runtime Model

The runtime is designed to keep language bindings thin while centralizing concurrency, IO, and lifecycle management in Rust.

## Execution Threads

- **Main Tokio runtime** – accepts connections, runs Axum router + middleware, and orchestrates background tasks.
- **Binding bridges** – per-language glue that converts requests/responses and coordinates async execution (e.g., Python event loop thread).
- **Worker pools** – CPU-bound tasks can be offloaded via `spawn_blocking` or binding-specific pools to keep the async reactor responsive.

## Lifecycle

1. **Bootstrap**: Your program creates an `App` and registers routes and their options.
2. **Serve**: The server checks the configuration, binds the address and accepts connections. It logs `server started`;
   your program installs the log subscriber.
3. **Handle**: Each request passes through middleware, validation, and the binding bridge before reaching user code.
4. **Stop**: The server finishes its work within a time limit and ends. See below.

## Stopping a Server

`App::run` stops on SIGINT or SIGTERM, unless `handle_signals` is off. In Rust, `App::start` returns a `ServerHandle`
instead of waiting, and does not react to signals. The handle has the bound address, which is how you find the port after
you set `port` to `0`. Its `stop` method tells the server to stop, `wait` waits for the end, and `shutdown` does both.

A server that is told to stop ends in this order:

1. It accepts connections for `stop_accept_window_ms` more, then closes the listener. The default is 1 second with `health`, and not at all without it.
2. It closes idle connections and lets each request in progress finish. An event stream or a WebSocket counts as a request
   in progress, for as long as it is open and until the last call of its handler has returned.
3. It runs the queued background tasks to their end. They also have a limit of their own, `drain_timeout_secs` in
   `background_tasks`.

All of this has to fit in `shutdown_timeout_ms`, 30 seconds by default. After that the server aborts what is left and
reports an error: `ServerError::DrainTimeout` with the number of aborted connections, or `ServerError::Background` for
tasks. A second signal aborts at once. A call of a WebSocket handler or an SSE producer that still runs is dropped. The
server then waits for up to one second for the last calls, `on_close` and `on_disconnect`. A WebSocket client gets a
close frame with code 1001, if it takes the data within half a second.

An open event stream or WebSocket therefore delays the end until the timeout. Close such connections in your handler if
the server has to end sooner.

## Configuration Surface

- **Server**: host, port, connection and body limits, timeouts. See [Configuration](../guides/configuration.md).
- **Middleware**: logging, tracing, auth, CORS, compression, and custom layers.
- **Validation**: JSON Schema enforcement with language-native type hints and DTOs.
- **Codegen hooks**: generate DTOs/handlers and keep fixtures in sync with OpenAPI/AsyncAPI specs.

More detail on the binding side lives in [Runtime and Middleware ADR](../adr/0002-runtime-and-middleware.md).
