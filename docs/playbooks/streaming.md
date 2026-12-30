# Streaming & Real-Time

The Rust, Python, TypeScript and Ruby `App` register Server-Sent Events (SSE) and WebSocket handlers. The PHP `App`
class has no method for either.

## WebSocket handler (Rust)

`App::websocket` takes a factory, which creates one handler for each connection. The factory reads the request of the
handshake from its `WebSocketContext`. An error of the factory is a normal problem response, and the connection does not
open.

The handler sends through its `WebSocketSender` at any time. Clone the sender to send from another task, and stop that
task with `WebSocketContext::cancellation`.

--8<-- "snippets/rust/websocket/app.md"

`App::websocket_route` takes a `WebSocketRoute`, which can have settings, a CORS policy and message schemas of its own.

## Server-Sent Events handler (Rust)

`App::sse` takes a factory, which creates one producer for each connection, so every client gets all events. `next_event`
runs once per event. Return `None` to end the stream; a browser then connects again.

--8<-- "snippets/rust/sse/app.md"

`App::sse_route` takes an `SseRoute`, which can have settings and event schemas of its own.

## Python, TypeScript and Ruby

`App.websocket` registers a handler that gets one connection, and `App.sse` one that returns the events of one client. A
client that disconnects stops the producer. In TypeScript the stop is cooperative: `stream.signal` aborts and the
iterator is asked to return, but a pending `await` goes on until it settles. Pass the signal to it, or listen for
`abort`.

A WebSocket handler that neither receives nor sends can keep a connection open after the client left: once eight
messages wait for it, the server stops reading the socket and does not see the close. The connection then ends at
`stream_idle_timeout_ms`, 60 seconds by default; with `0` it stays until the handler receives or the server stops.

=== "Python"

    --8<-- "snippets/python/streaming/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/streaming/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/streaming/app.md"

## Test a streaming handler

`TestClient.from_app` (`TestClient.fromApp` in TypeScript) serves the application on a free local port.

=== "Python"

    --8<-- "snippets/python/streaming/test.md"

=== "TypeScript"

    --8<-- "snippets/typescript/streaming/test.md"

=== "Ruby"

    --8<-- "snippets/ruby/streaming/test.md"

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
