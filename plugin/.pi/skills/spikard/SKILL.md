---
description: Scaffold Spikard projects and generate code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL schemas using the Spikard CLI or its MCP server. Use when building or updating Spikard-based apps, fixtures, or agent workflows that should prefer code generation over handwritten boilerplate.
license: MIT
metadata:
    author: spikard
name: spikard
---

<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:2ea62e3faa96b49eade68a6235581f6b371760d97284ed25dacb347380a36fca
Source-Hash: blake3:7a5f7851a1e1e076d97eddac7a5e20ec5527e9ca1eb23d4e1bf04dc0acedb51b
Schema-Version: v1
-->

# Spikard Codegen-First Workflows

Spikard is a Rust-centric framework with polyglot bindings and a codegen-first CLI. For agent workflows, prefer the MCP server because it exposes the same scaffolding, generation, validation, and fixture flows as structured tools instead of shell output.

Use this skill when the task involves:

- Scaffolding a new Spikard project
- Generating handlers or types from API schemas
- Building AsyncAPI fixtures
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
- `validate_asyncapi`
- `doctor`
- `get_features`

Read [references/mcp-tools.md](references/mcp-tools.md) when you need parameter details or defaults.

## CLI Fallback

If MCP is unavailable, use the CLI directly. Both call the same code. The DTO names differ: the CLI spells them `dry-schema` and `readonly-class`, MCP `dry_schema` and `readonly_class`.

## Toolchains

The `generate` commands and tools run no language toolchain. Run `spikard doctor`, or the `doctor` tool, to type-check, lint and build a project and to see which tools are missing.

Read:

- [references/cli-reference.md](references/cli-reference.md) for command syntax
- [references/codegen-workflows.md](references/codegen-workflows.md) for schema-to-code workflows
- [references/project-scaffolding.md](references/project-scaffolding.md) for `spikard init`

## Working Style

- Prefer generated scaffolding over handwritten boilerplate.
- Validate schemas before broad generation when the source spec may be invalid.
- `generate openapi` and `generate asyncapi` keep the handler file on later runs and replace the other files. Edit only the handler file.

## References

- [references/mcp-tools.md](references/mcp-tools.md): MCP tool names, parameters, and defaults
- [references/cli-reference.md](references/cli-reference.md): CLI commands and examples
- [references/codegen-workflows.md](references/codegen-workflows.md): Generation flows by schema type
- [references/testing-and-fixtures.md](references/testing-and-fixtures.md): AsyncAPI fixtures and validation
- [references/language-bindings.md](references/language-bindings.md): Binding expectations and install hints
- [references/project-scaffolding.md](references/project-scaffolding.md): Project initialization rules and outputs
