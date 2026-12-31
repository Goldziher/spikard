# Streaming & Real-Time

The Rust crate registers Server-Sent Events (SSE) and WebSocket handlers on `App`. The Python, TypeScript,
Ruby and PHP `App` classes have no method for either.

## WebSocket handler (Rust)

`App::websocket` takes a factory, which creates one handler for each connection. The factory reads the request of the
handshake from its `WebSocketContext`. An error of the factory is a normal problem response, and the connection does not
open.

The handler sends through its `WebSocketSender` at any time. Clone the sender to send from another task, and stop that
task with `WebSocketContext::cancellation`.

--8<-- "snippets/rust/websocket/app.md"

`App::websocket_route` takes a `WebSocketRoute`, which can have settings, a CORS policy and message schemas of its own.

A browser may connect only from the origin of the server, unless `WebSocketConfig::allowed_origins` or a CORS policy
that lists origins says otherwise. A CORS policy of `*` does not count: set `allowed_origins: ["*"]` to accept every
page. See [Server settings](../guides/configuration.md#server-settings).

## Server-Sent Events handler (Rust)

`App::sse` takes a factory, which creates one producer for each connection, so every client gets all events. `next_event`
runs once per event. Return `None` to end the stream; a browser then connects again.

--8<-- "snippets/rust/sse/app.md"

`App::sse_route` takes an `SseRoute`, which can have settings and event schemas of its own.

## Test a streaming handler

Example pending: Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Best practices

- Set appropriate content types (`application/x-ndjson`, `text/event-stream`)
- Handle client disconnects gracefully; stop producing when the connection closes
- Implement keepalive for long-lived connections to prevent proxy timeouts
- Use exponential backoff for retry logic
- Track active connections and clean up resources in finally blocks
- Add authentication middleware before handler execution
- Test disconnect scenarios and ensure proper cleanup
- Monitor memory usage with slow consumers and implement backpressure
