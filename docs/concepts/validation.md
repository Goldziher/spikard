# Validation Engine

Validation is contract-first: JSON Schema shapes everything from handler signatures to generated clients and tests.

## Principles

- **Schema everywhere** – request bodies, params, headers, and cookies validate against JSON Schema.
- **Language-native types** – msgspec/Pydantic (Python), Zod/TypeScript types, serde (Rust), and RBS (Ruby) stay aligned with the canonical schema.
- **Fail fast** – invalid inputs never reach handlers. HTTP responses are not checked against their schema.

## Sources of Truth

- **Code-first**: derive schemas from DTOs in each language and register them with the runtime.
- **Spec-first**: feed OpenAPI/AsyncAPI into the CLI to generate DTOs/handlers, fixtures, and contract tests.

## Error Model

- An error is an RFC 9457 problem document with a stable `code`; see [HTTP Errors](../errors.md)
- Clear pointer paths to failing fields and one status for each kind of failure: 422 when a request does not match its schema, 400 when its syntax is malformed, 500 for an unhandled failure

For implementation notes and trade-offs, see [ADR 0003](../adr/0003-validation-and-fixtures.md).
