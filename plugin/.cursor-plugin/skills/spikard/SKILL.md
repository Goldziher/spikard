---
description: Scaffold Spikard projects and generate code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL schemas using the Spikard CLI or its MCP server. Use when building or updating Spikard-based apps, fixtures, test apps, or agent workflows that should prefer code generation over handwritten boilerplate.
license: MIT
metadata:
    author: spikard
name: spikard
---

<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:0002b9cb41b7ddad39056c8043c8599371c44915c818321acb9877b79b485a64
Source-Hash: blake3:794c727549a5d50094a9288d5f57bee13bc4662978cba98f1d5680930162a4c8
Schema-Version: v1
-->

# Spikard Codegen-First Workflows

Spikard is a Rust-centric framework with polyglot bindings and a codegen-first CLI. For agent workflows, prefer the MCP server because it exposes the same scaffolding, generation, validation, and fixture flows as structured tools instead of shell output.

Use this skill when the task involves:

- Scaffolding a new Spikard project
- Generating handlers or types from API schemas
- Building AsyncAPI fixtures or language-specific test apps
- Validating AsyncAPI schemas before generation
- Driving Spikard from an agent through MCP instead of shelling out repeatedly

## Use MCP First

Start the tracked MCP server from an installed MCP-enabled CLI (the Python and Node bindings do not install this binary):

```bash
cargo install spikard-cli --locked
spikard mcp
```

Default transport is `stdio`. HTTP transport exists behind the `mcp-http` Cargo feature and is not the default workflow.

Use the MCP tools for:

- `init_project`
- `generate_openapi`
- `generate_asyncapi_handlers`
- `generate_jsonrpc`
- `generate_graphql`
- `generate_protobuf`
- `generate_php_dto`
- `generate_sql`
- `generate_asyncapi_fixtures`
- `generate_asyncapi_test_app`
- `generate_asyncapi_bundle`
- `validate_asyncapi`
- `get_features`

Read [references/mcp-tools.md](references/mcp-tools.md) when you need parameter details or defaults.

## CLI Fallback

If MCP is unavailable, use the CLI directly. Both call the same code. The DTO names differ: the CLI spells them `dry-schema` and `readonly-class`, MCP `dry_schema` and `readonly_class`.

## Toolchain Requirement

The `generate` commands and tools, except SQL and PHP DTO, check their output with the target language's own tools before they write it. A missing tool fails the call and writes nothing. For Python, Ruby, PHP and Rust the check also reads files of the Spikard source checkout that the binary was built from, so a binary installed from a registry or release archive can fail there. Read the reported error; do not retry unchanged. [references/codegen-workflows.md](references/codegen-workflows.md) lists the tools.

Read:

- [references/cli-reference.md](references/cli-reference.md) for command syntax
- [references/codegen-workflows.md](references/codegen-workflows.md) for schema-to-code workflows
- [references/project-scaffolding.md](references/project-scaffolding.md) for `spikard init`

## Working Style

- Prefer generated scaffolding over handwritten boilerplate.
- Validate schemas before broad generation when the source spec may be invalid.
- For AsyncAPI work, keep fixtures and generated test apps in sync.
- Regeneration overwrites the output file. Keep handler code you wrote in another file.

## References

- [references/mcp-tools.md](references/mcp-tools.md): MCP tool names, parameters, and defaults
- [references/cli-reference.md](references/cli-reference.md): CLI commands and examples
- [references/codegen-workflows.md](references/codegen-workflows.md): Generation flows by schema type
- [references/testing-and-fixtures.md](references/testing-and-fixtures.md): AsyncAPI fixtures, test apps, and validation
- [references/language-bindings.md](references/language-bindings.md): Binding expectations and install hints
- [references/project-scaffolding.md](references/project-scaffolding.md): Project initialization rules and outputs
