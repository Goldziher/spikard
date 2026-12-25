# Streaming & Async IO

The Rust core serves HTTP, WebSocket and SSE from one server.

## Capabilities

- **WebSocket**: a handler gets each text message as JSON and can answer it with one JSON message. It cannot send a
  message on its own ([#148](https://github.com/Goldziher/spikard/issues/148)).
- **Server-Sent Events**: a producer returns one event after another. All clients of a route share the producer. The
  server sends a keep-alive comment every 15 seconds.
- **Streamed response bodies**: a Rust `Handler` can build its body from a stream of byte chunks.

## Validation

`websocket_with_schemas` and `sse_with_schema` take JSON Schemas. A message that does not match does not reach the
handler, and an answer that does not match is not sent. In the place of an event that does not match, the client gets the
data `validation_error`.

## Server-Sent Events and WebSocket

The Rust `App` registers both. See [Streaming & Real-Time](../playbooks/streaming.md) for examples. The
Python, TypeScript, Ruby and PHP `App` classes have no method for either.

[ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) sets what 1.0.0 will guarantee for these protocols.
