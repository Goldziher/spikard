---
type: Concept
title: Code Generation
x-ai-rulez:
  kind: domain
  id: code-generation
---

# Code Generation

Spikard reads an API description and writes models and handler stubs. The commands are in `crates/spikard-cli/src/cli.rs` and the MCP tools in `crates/spikard-cli/src/mcp/server.rs`. Both call the functions in `crates/spikard-cli/src/operations/`, whose request types are the arguments of the command and of the tool. Add an option there, not in a front end.

## Where the code is

| Input | Parser and generators |
| --- | --- |
| OpenAPI | `crates/spikard-cli/src/codegen/openapi.rs`, with `php.rs` and `elixir.rs` for the preview languages |
| AsyncAPI | `crates/spikard-cli/src/codegen/asyncapi/` |
| OpenRPC | `crates/spikard-cli/src/codegen/openrpc.rs` |
| GraphQL | `crates/spikard-cli/src/codegen/graphql/` |
| Protobuf | `crates/spikard-cli/src/codegen/protobuf/` |
| SQL | `crates/spikard-codegen/src/sql/`, called from `crates/spikard-cli/src/codegen/sql.rs` |

For Python, TypeScript, Ruby and Rust, the code of the first three comes from `crates/spikard-codegen`: `src/frontend/` reads the document, `src/ir/` holds the result and `src/backend/` renders it with one set of templates per language.

`crates/spikard-cli/src/codegen/engine.rs` dispatches a request. Generation runs no toolchain; `crates/spikard-cli/src/doctor.rs` runs the checks of a project.

The generators for AsyncAPI fixtures, AsyncAPI test applications and the PHP DTO classes serve only this repository. They are not commands of `spikard`: run `cargo run -p spikard-cli --example repository-tools -- --help`.

Two things with similar names are not code generation from a spec:

- `crates/spikard-http/src/openapi/` builds an OpenAPI 3.1.0 document from the registered routes at runtime.
- alef generates the language bindings and the e2e suites from the Rust API and `fixtures/`.

## Output languages

Python, TypeScript, Rust, Ruby, PHP and Elixir. SQL writes route metadata, an OpenAPI 3.1 document and a language sidecar, not handler code.

## v1.0.0 design

Not all of this has shipped. ADR 0032: one intermediate representation in `spikard-codegen`, templates with one escaping module per language, generated files separate from user-owned files, `--check` and `--diff`, and no toolchain calls from `spikard generate`. ADR 0033 gives the CLI and the MCP server one operation layer and a JSON contract.

## Tests

Check a change of a generator by running the real command or the library function, not only by comparing the text of a snapshot. Keep the AsyncAPI fixtures and the generated test applications in step with their schema.

- `crates/spikard-cli/tests/` covers the CLI, the engine and the generators.
- Spec inputs: `testing_data/schemas/`, `testing_data/openapi_schemas/`, `testing_data/asyncapi_schemas/`, `testing_data/openrpc_schemas/` and `testing_data/sql_handlers/`.
