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
2. **Serve**: the server binds to `127.0.0.1:8000`, unless you [configure](../guides/configuration.md) another address.
3. **Handle**: each request passes the middleware and the validation of its route before it reaches your handler.
4. **Stop**: on SIGINT or SIGTERM the server accepts no new connections and waits for the open requests. Set
   `graceful_shutdown` to `false` to stop at once.

`shutdown_timeout` is accepted, but nothing applies it: the server waits until the last request ends.

## Logging

The Rust crates emit `tracing` events and install no subscriber. A Rust application installs one itself. See
[Logging & Tracing](../playbooks/logging.md) for request IDs and HTTP traces.

[ADR 0028](../adr/0028-define-the-request-pipeline-order.md) sets the request pipeline planned for 1.0.0.
