---
type: Concept
title: Code Generation
x-ai-rulez:
  kind: domain
  id: code-generation
---

# Code Generation

Spikard reads an API description and writes models, handler stubs or fixtures. The commands are in `crates/spikard-cli/src/cli.rs`; the MCP tools in `crates/spikard-cli/src/mcp/server.rs` call the same functions in `crates/spikard-cli/src/app.rs`.

## Where the code is

| Input | Parser and generators |
| --- | --- |
| OpenAPI | `crates/spikard-cli/src/codegen/openapi.rs` and one file per language beside it |
| AsyncAPI | `crates/spikard-cli/src/codegen/asyncapi/` |
| OpenRPC | `crates/spikard-cli/src/codegen/openrpc/` |
| GraphQL | `crates/spikard-cli/src/codegen/graphql/` |
| Protobuf | `crates/spikard-cli/src/codegen/protobuf/` |
| SQL | `crates/spikard-codegen/src/sql/`, called from `crates/spikard-cli/src/codegen/sql.rs` |

`crates/spikard-cli/src/codegen/engine.rs` dispatches a request. `crates/spikard-cli/src/codegen/quality/` runs the target language's toolchain on the result; a missing tool fails the command.

Two things with similar names are not code generation from a spec:

- `crates/spikard-http/src/openapi/` builds an OpenAPI 3.1.0 document from the registered routes at runtime.
- alef generates the language bindings and the e2e suites from the Rust API and `fixtures/`.

## Output languages

Python, TypeScript, Rust, Ruby, PHP and Elixir. SQL writes route metadata, an OpenAPI 3.1 document and a language sidecar, not handler code.

## v1.0.0 design

ADR 0032 (proposed): one intermediate representation in `spikard-codegen`, templates with one escaping module per language, generated files separate from user-owned files, `--check` and `--diff`, and no toolchain calls from `spikard generate`. ADR 0033 (proposed) gives the CLI and the MCP server one operation layer and a JSON contract.

## Tests

- `crates/spikard-cli/tests/` covers the CLI, the engine and the generators.
- Spec inputs: `testing_data/schemas/`, `testing_data/openapi_schemas/`, `testing_data/asyncapi_schemas/`, `testing_data/openrpc_schemas/` and `testing_data/sql_handlers/`.
