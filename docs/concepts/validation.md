# Validation Engine

A route validates requests against JSON Schema in the Rust core, before the handler runs.

## Principles

- **Schema everywhere** – request bodies, params, headers, and cookies validate against JSON Schema.
- **Language-native types** – the binding derives the schema of the body from a type of the language: a class in Python and PHP, a Zod schema in TypeScript, a type with `JsonSchema` in Rust.
- **Fail fast** – invalid inputs never reach handlers. Responses are checked only when you [turn it on](#response-validation).

## Sources of Truth

- **Code-first**: derive schemas from DTOs in each language and register them with the runtime.
- **Spec-first**: feed OpenAPI/AsyncAPI into the [CLI](../guides/code-generation.md) to generate types and handler stubs.

## Response Validation

`ServerConfig::response_validation` decides what happens when a response does not match the response schema of its route:

| Mode | Client receives | Log |
| --- | --- | --- |
| `Off` (default) | The response, which is not checked | Nothing |
| `Log` | The response | A warning |
| `Enforce` | A `500` problem with the code [`response_validation_failed`](../errors/response-validation-failed.md) | An error |

`ServerConfig::development()` uses `Log`.

The log event is in the span of the request. It has the location and the kind of up to 20 failures, such as `body.id: missing`, but no value of the response. The client learns of a failure in detail only when `expose_error_details` is on.

The check covers JSON bodies with a 2xx status, static responses and the answers to JSON-RPC calls included. Bytes and text count as JSON when their content type is `application/json` or ends with `+json`; the server then parses them once more, which costs time on large responses. These responses are not checked:

- a stream or Server-Sent Events
- a response with another status, with `206`, or without a body
- a body with a `Content-Encoding` that the handler set
- the response of a lifecycle hook, and what an `on_response` hook changes

In `Enforce` mode, a mismatch runs the `on_error` hooks and not the `on_response` hooks.

## Error Model

- An error is an RFC 9457 problem document with a stable `code`; see [HTTP Errors](../errors.md)
- Each validation failure names its field in `loc`, for example `["body", "username"]`
- `errors` lists the first 100 failures, or fewer when their locations and messages are longer than 64 KiB
- `422` for a request that does not match its schema, `400` for a body that is not valid JSON, and `500` for an unhandled
  failure

For implementation notes and trade-offs, see [ADR 0003](../adr/0003-validation-and-fixtures.md).
