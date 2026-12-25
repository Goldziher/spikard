---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
supersedes: ["0006", "0011"]
---

# Scope the streaming and RPC protocols for v1.0.0

## Context and Problem Statement

ADR 0006 lists SSE, WebSocket and streaming as runtime features, ADR 0010 to 0012 describe gRPC generation, bindings and tests, and ADR 0013 describes GraphQL. The implementations are uneven. WebSocket is JSON request and reply only, with no server push and no connection context. SSE shares one producer across all clients and does not signal disconnect. Neither is registrable from any binding. JSON-RPC does not pass parameters to handlers and has its own dispatch path. gRPC has no integration test over the built-in server, which does not appear to enable HTTP/2, and several of its settings are never read; no binding exposes gRPC handlers. GraphQL is POST only, without subscriptions or resolver context, and the bindings expose test schemas. Which protocols are part of the 1.0 guarantee, and in what shape?

## Decision Drivers

- The agent surface (ADR 0031) needs JSON-RPC and SSE to be solid.
- Token and event streaming is the most common agent-era workload.
- A protocol that is in the guarantee must work from every Tier 1 binding.

## Considered Options

- Stable SSE, WebSocket and JSON-RPC; preview gRPC and GraphQL in Rust only
- Stabilise all five protocols
- Stabilise HTTP only and mark every other protocol preview

## Decision Outcome

Chosen option: "Stable SSE, WebSocket and JSON-RPC; preview gRPC and GraphQL in Rust only", because those three are what the agent surface and streaming workloads need, and they can be finished across the Tier 1 bindings.

Stable at 1.0, in Rust and every Tier 1 binding:

- **Streaming responses and SSE.** A handler returns a byte stream or an event stream (ADR 0029). Each connection gets its own producer. Events carry id, event name, data and retry; `Last-Event-ID` reaches the handler; client disconnect cancels the producer and fires a callback; keep-alive comments are configurable; backpressure is bounded.
- **WebSocket.** A connection-oriented handler with open, message and close callbacks, a connection context, text and binary frames, server-initiated sends, ping and pong, and close codes. Limits and origin checks follow ADR 0030. Message schemas from AsyncAPI are validated in both directions when configured.
- **JSON-RPC 2.0.** Methods are routes: each call and each batch item is dispatched as ADR 0028 specifies, with its parameters validated against the method schema and passed to the handler. Errors map to JSON-RPC error objects whose data is the problem document (ADR 0029). OpenRPC is generated from the same metadata.
- **Upgrades and streams pass the pipeline.** The handshake request of an SSE or WebSocket route runs through authentication, rate limiting and hooks like any request.

Preview at 1.0, Rust crates only, outside the stability policy (ADR 0027):

- **gRPC.** The built-in server enables HTTP/2, and unary and streaming calls have integration tests before the preview is advertised. Host-language gRPC handlers are post-1.0. ADR 0011, which describes binding support that does not exist, is superseded by this record when it is accepted; ADR 0010 and 0012 stand for the Rust side.
- **GraphQL.** `spikard-graphql` stays below 1.0. Test schemas leave the published facade.

This record supersedes ADR 0006 and ADR 0011 when accepted.

### Consequences

- Good, because the streaming story is complete where agents need it.
- Good, because gRPC and GraphQL stop being claimed for bindings that cannot serve them.
- Bad, because README and feature lists lose gRPC and GraphQL from the cross-language claims.
- Bad, because WebSocket and SSE must be designed into the alef service templates, from which they are excluded today.

### Confirmation

Fixture categories for SSE, WebSocket and JSON-RPC run in the real-binding e2e suite of every Tier 1 binding (ADR 0034), including disconnect, per-connection isolation and handshake authentication. A gRPC integration test over the built-in server gates the preview label.

## Pros and Cons of the Options

### Stable SSE, WebSocket and JSON-RPC; preview gRPC and GraphQL in Rust only

- Good, because scope matches need and capacity.
- Bad, because two advertised protocols are demoted.

### Stabilise all five protocols

- Good, because nothing is demoted.
- Bad, because gRPC and GraphQL handlers would have to be built in every Tier 1 binding.

### Stabilise HTTP only and mark every other protocol preview

- Good, because it is the least work.
- Bad, because the agent surface cannot be stable on preview transports.

## More Information

- ADR 0006 and ADR 0011 (to be superseded), ADR 0010, ADR 0012, ADR 0013, ADR 0028, ADR 0031.
- Tracking epic: [#148](https://github.com/Goldziher/spikard/issues/148).
