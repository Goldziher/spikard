# Validation Engine

Validation is contract-first: JSON Schema shapes everything from handler signatures to generated clients and tests.

## Principles

- **Schema everywhere** – request bodies, params, headers, and cookies validate against JSON Schema.
- **Language-native types** – msgspec/Pydantic (Python), Zod/TypeScript types, serde (Rust), and RBS (Ruby) stay aligned with the canonical schema.
- **Fail fast** – invalid inputs never reach handlers. Responses are checked only when you [turn it on](#response-validation).

## Sources of Truth

- **Code-first**: derive schemas from DTOs in each language and register them with the runtime.
- **Spec-first**: feed OpenAPI/AsyncAPI into the CLI to generate DTOs/handlers, fixtures, and contract tests.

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
- Clear pointer paths to failing fields and one status for each kind of failure: 422 when a request does not match its schema, 400 when its syntax is malformed, 500 for an unhandled failure
- `errors` lists the first 100 failures, or fewer when their locations and messages are longer than 64 KiB

For implementation notes and trade-offs, see [ADR 0003](../adr/0003-validation-and-fixtures.md).
