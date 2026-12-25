# Streaming & Async IO

The Rust core serves HTTP, WebSocket and SSE from one server.

## Capabilities

- **WebSockets**: bidirectional handlers with typed messages and backpressure-aware send/receive loops.
- **Server-Sent Events**: push event streams with graceful client disconnect handling.
- **Chunked responses**: stream files or long-running computations without buffering everything in memory.

## Concurrency Model

- Built on Tokio with cooperative scheduling
- Binding bridges expose async primitives that map to the language runtime (e.g., Python event loop thread, Node async iterators)
- Cancellation and shutdown signals propagate through middleware and handlers

## Validation for Streaming

- Envelope/message schemas validated per message when configured
- Connection-level auth and capability checks enforced in middleware before the handler executes

## Streaming Response

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Server-Sent Events and WebSocket

The Rust `App` registers both. See [Streaming & Real-Time](../playbooks/streaming.md) for examples. The
Python, TypeScript, Ruby and PHP `App` classes have no method for either.

[ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) sets what 1.0.0 will guarantee for these protocols.
