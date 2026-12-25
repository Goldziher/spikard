# Validation Engine

A route validates requests against JSON Schema in the Rust core, before the handler runs.

## Principles

- **Schema everywhere** – request bodies, params, headers, and cookies validate against JSON Schema.
- **Language-native types** – the binding derives the schema of the body from a type of the language: a class in Python and PHP, a Zod schema in TypeScript, a type with `JsonSchema` in Rust.
- **Fail fast** – invalid inputs never reach handlers. HTTP responses are not checked against their schema.

## Sources of Truth

- **Code-first**: derive schemas from DTOs in each language and register them with the runtime.
- **Spec-first**: feed OpenAPI/AsyncAPI into the [CLI](../guides/code-generation.md) to generate types and handler stubs.

## Error Model

- An error is an RFC 9457 problem document with a stable `code`; see [HTTP Errors](../errors.md)
- Each validation failure names its field in `loc`, for example `["body", "username"]`
- `422` for a request that does not match its schema, `400` for a body that is not valid JSON, and `500` for an unhandled
  failure

For implementation notes and trade-offs, see [ADR 0003](../adr/0003-validation-and-fixtures.md).
