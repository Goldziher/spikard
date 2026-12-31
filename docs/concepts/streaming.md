# Streaming & Async IO

The Rust core serves HTTP, WebSocket and SSE from one server.

## Capabilities

- **WebSocket**: a factory creates one handler for each connection. The handler gets every text and binary message as it
  arrived, and can send at any time, also from another task.
- **Server-Sent Events**: a factory creates one producer for each connection, which returns one event after another, so
  every client gets all events. The server sends a keep-alive comment every 15 seconds.
- **Streamed response bodies**: a Rust `Handler` can build its body from a stream of byte chunks.

## Origins of WebSocket handshakes

A WebSocket route accepts pages of its own origin only. To accept others, list them in
`WebSocketConfig::allowed_origins`, or give the route a CORS policy that lists them. A CORS policy of `*` is not taken
over; see [Server settings](../guides/configuration.md#server-settings).

## Validation

`WebSocketRoute::schemas` and `SseRoute::schemas` take JSON Schemas, and `from_asyncapi` takes them from an AsyncAPI
document. A message of a client that does not match does not reach the handler, and the client gets a problem document. A
message or an event of the server that does not match is not sent, and the server logs the failure.

## Server-Sent Events and WebSocket

The Rust `App` registers both. See [Streaming & Real-Time](../playbooks/streaming.md) for examples. The
Python, TypeScript, Ruby and PHP `App` classes have no method for either.

[ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) sets what 1.0.0 will guarantee for these protocols.
