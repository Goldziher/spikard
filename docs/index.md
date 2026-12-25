# Spikard Documentation

Spikard is a codegen-first web toolkit: one Rust core, and 14 language bindings that alef generates from it. It is for teams that write services in more than one language, and that want an API contract (OpenAPI, AsyncAPI, GraphQL SDL, OpenRPC or Protobuf) to come before the handlers. Its goal is the same Rust routing, validation and middleware in every language that has a server (the [features page](features.md) shows what each binding has today), with one command-line tool that writes types and handler stubs from the contract, for you or for a coding agent over MCP.

!!! warning "Experimental"

    Spikard is experimental and pre-1.0. APIs change between releases and not every binding is at the
    same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted
    at this stage: [open an issue](https://github.com/Goldziher/spikard/issues) if something is
    wrong, awkward, or missing.

## Binding tiers

| Tier from 1.0.0 | Bindings | Promise |
| --- | --- | --- |
| 1: stable | Python, TypeScript/Node, Ruby | Semantic versioning |
| 2: preview | PHP, Elixir, Go, Java, Kotlin, C#, C FFI | May break in any release; the [C ABI rules](concepts/versioning.md#c-abi) still apply |
| 3: experimental | Swift, Dart, Zig, WebAssembly, Kotlin-Android | None |

No tier is in force before 1.0.0. See [Versioning and stability](concepts/versioning.md#binding-tiers).

## Hello Route (pick a binding)

=== "Python"

    --8<-- "snippets/python/hello_route.md"

=== "TypeScript"

    --8<-- "snippets/typescript/hello_route.md"

=== "Ruby"

    --8<-- "snippets/ruby/hello_route.md"

=== "PHP"

    --8<-- "snippets/php/hello_route.md"

=== "Rust"

    --8<-- "snippets/rust/hello_route.md"

## Documentation Map

- **[Getting Started](getting-started/quickstart.md)** – First route in each language plus how to run it.
- **[Installation](getting-started/installation.md)** – Binding install commands and repo setup.
- **[Comparison](comparison.md)** – Spikard next to FastAPI, Hono, Rails and Axum.
- **[Guides](guides/routing.md)** – Routing, requests/responses, middleware, validation, dependency injection, deployment.
- **[Concepts](concepts/architecture.md)** – Architecture, runtime model, validation, middleware, streaming internals.
- **[Reference](reference/feature-parity.md)** – Cross-language feature parity, types, and configuration surface.
- **[CLI](cli/usage.md)** – Scaffolding projects and running the code generators with `spikard-cli`.
- **[Security policy](https://github.com/Goldziher/spikard/blob/main/SECURITY.md)** – Supported versions and how to report a vulnerability.
- **[ADRs](adr-index.md)** – Design history and rationale behind the runtime.

## Getting Help

- **Questions / bugs**: open an issue on [GitHub](https://github.com/Goldziher/spikard).
- **Chat**: join the community Discord (`https://discord.gg/pXxagNK2zN`).
- **Contributing**: see [Contributing](contributing.md) for coding standards, environment setup, and testing instructions.
