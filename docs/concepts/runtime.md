# Runtime Model

The server, its concurrency and its lifecycle are in Rust. A binding converts requests and responses, and calls the
handler.

## Threads

- **Tokio runtime** – accepts connections and runs the Axum router, the middleware and the validation.
- **Binding bridge** – calls the handler by the rules of its language. In Python, for example, the call runs on a
  blocking thread and a coroutine runs on an event loop of its own thread. See
  [Python Binding Architecture](../python/architecture.md).

## Lifecycle

1. **Start**: your program creates an `App`, registers routes and their options, and calls `run()`.
2. **Serve**: the server checks the configuration, binds to `127.0.0.1:8000`, unless you
   [configure](../guides/configuration.md) another address, and logs `server started`.
3. **Handle**: each request passes the middleware and the validation of its route before it reaches your handler.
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

## Logging

The Rust crates emit `tracing` events and install no subscriber. A Rust application installs one itself. See
[Logging & Tracing](../playbooks/logging.md) for request IDs and HTTP traces.

[Middleware](middleware.md#request-pipeline) lists the steps of a request.
