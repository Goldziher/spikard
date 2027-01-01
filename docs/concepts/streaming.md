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

The `App` of Rust, Python, TypeScript and Ruby registers both. See [Streaming & Real-Time](../playbooks/streaming.md)
for examples. The PHP `App` class has no method for either.

In Python, TypeScript and Ruby, the handler of a WebSocket route gets one connection, and the connection is open while the
handler runs. The handler of a server-sent events route returns the events of one client: an async generator in Python and
TypeScript, an `Enumerator` in Ruby. These routes do not validate messages against a schema. In Ruby, each open connection
has a thread of its own.

[ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) sets what 1.0.0 will guarantee for these protocols.
