---
type: Playbook
title: Spikard
description: Scaffold Spikard projects and generate code from OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL schemas using the Spikard CLI or its MCP server. Use when building or updating Spikard-based apps or agent workflows that should prefer code generation over handwritten boilerplate.
x-ai-rulez:
  kind: skill
  id: spikard
  metadata:
    license: MIT
    metadata:
      author: spikard
      version: "0.18.0"
    name: spikard
---

# Spikard Codegen-First Workflows

Spikard is a Rust-centric framework with polyglot bindings and a codegen-first CLI. For agent workflows, prefer the MCP server because it exposes the same scaffolding, generation and validation flows as structured tools instead of shell output.

Use this skill when the task involves:

- Scaffolding a new Spikard project
- Generating handlers or types from API schemas
- Validating API schemas before generation
- Driving Spikard from an agent through MCP instead of shelling out repeatedly

## Use MCP First

The plugin starts the MCP server. To start it yourself, install the CLI (the Python and Node bindings do not contain it):

```bash
npm install -g @spikard/cli
spikard mcp
```

Default transport is `stdio`. HTTP transport exists and is not the default workflow.

Use the MCP tools for:

- `init_project`
- `generate_project`
- `generate_openapi`
- `generate_asyncapi_handlers`
- `generate_jsonrpc`
- `generate_graphql`
- `generate_protobuf`
- `generate_sql`
- `validate`
- `doctor`
- `get_features`
- `explain_error`

Read [references/mcp-tools.md](references/mcp-tools.md) when you need parameter details or defaults.

## CLI Fallback

If MCP is unavailable, use the CLI directly. Both call the same code and take the same option values.

## Toolchains

Generation needs no language toolchain and does not check the code. Call `doctor` (`spikard doctor`) for the type checks, linters and builds of a project; it is the only tool that runs programs.

Read:

- [references/cli-reference.md](references/cli-reference.md) for command syntax
- [references/codegen-workflows.md](references/codegen-workflows.md) for schema-to-code workflows
- [references/project-scaffolding.md](references/project-scaffolding.md) for `spikard init`

## Working Style

- Prefer generated scaffolding over handwritten boilerplate.
- Validate schemas before broad generation when the source spec may be invalid.
- Regeneration replaces the files that Spikard generated and keeps the handler files that it created for you to edit. The header of a file says which it is.
- When a call fails, pass the `code` of the error to `explain_error` before you retry.

## References

- [references/mcp-tools.md](references/mcp-tools.md): MCP tool names, parameters, and defaults
- [references/cli-reference.md](references/cli-reference.md): CLI commands and examples
- [references/codegen-workflows.md](references/codegen-workflows.md): Generation flows by schema type
- [references/errors.md](references/errors.md): Error reports, exit codes and existing files
- [references/language-bindings.md](references/language-bindings.md): Binding expectations and install hints
- [references/project-scaffolding.md](references/project-scaffolding.md): Project initialization rules and outputs
