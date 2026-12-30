---
type: Decision
title: Codegen And Serialization
x-ai-rulez:
  kind: rule
  id: codegen-and-serialization
  metadata:
    priority: high
---

# Code Generation and Serialization

`spikard generate` lives in `crates/spikard-cli/src/codegen/`; `crates/spikard-codegen` holds the OpenAPI document model and the SQL-to-HTTP pipeline.

## Inputs today

- OpenAPI: a document parsed with an OpenAPI 3.0 model. The documents Spikard itself emits are 3.1.0.
- AsyncAPI 3.0 with WebSocket or SSE channels.
- OpenRPC 1.3.x for JSON-RPC 2.0 handlers.
- GraphQL SDL or introspection JSON, Protobuf, and SQL queries annotated with `@http`.
- Output languages: Python, TypeScript, Rust, Ruby, PHP and Elixir.

ADR 0032 decides to rebuild this on one intermediate representation; that work has not all shipped. Its 1.0 guarantee covers OpenAPI, AsyncAPI and OpenRPC for Rust, Python, TypeScript and Ruby; PHP, Elixir, GraphQL, Protobuf and SQL stay previews.

## Generated code requirements

- Emit the error shape of the protocol: RFC 9457 problem details over HTTP, the `errors` array for GraphQL, the error object for JSON-RPC.
- Enforce the types, formats, patterns and limits the schema states.
- Never write a spec string into generated code without the target language's escaping.
- Output is deterministic: no unsorted map iteration.

## Serialization

- Do not describe conversion as zero-copy. The binding bridges pass requests and responses as JSON today; ADR 0029 decides to replace that with bytes plus a content type.
- Measure performance on release builds (`mise run rust:build:release`), never debug builds.
