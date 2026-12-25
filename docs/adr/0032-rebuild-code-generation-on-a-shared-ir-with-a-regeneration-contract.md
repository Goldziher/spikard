---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
supersedes: "0004"
amends: ["0010"]
---

# Rebuild code generation on a shared IR with a regeneration contract

## Context and Problem Statement

Spikard calls itself codegen-first, and ADR 0004 records the design. The implementation has moved away from it. Generation lives in `spikard-cli` as thousands of string-building call sites across per-language generator files with repeated helpers, while `spikard-codegen` holds about 3,500 lines. Every `generate` command runs quality gates that shell out to language toolchains using paths fixed at compile time inside a Spikard checkout, so an installed binary is unlikely to generate anything. Output is a single file of models and handler stubs for six languages; there are no clients, no tests, no auth wiring, and regeneration overwrites the stubs a user has filled in. Protobuf uses a hand-written line parser, OpenAPI 3.1 is claimed but parsed with a 3.0 model, and two generators iterate unsorted maps. What does code generation guarantee at 1.0?

## Decision Drivers

- An installed `spikard` binary must generate correct code with no toolchain other than itself.
- Regenerating after a spec change must never destroy user code.
- Output must be deterministic, safe against hostile specs and checked against the real packages.
- The guaranteed matrix must be small enough to test fully.

## Considered Options

- A shared intermediate representation in `spikard-codegen` with templates, a generated and user-owned file split, and a guaranteed matrix
- Harden the existing generators in place
- Delegate to external generators and keep only route wiring

## Decision Outcome

Chosen option: "A shared intermediate representation in `spikard-codegen` with templates, a generated and user-owned file split, and a guaranteed matrix", because the defects are structural: they come from per-language string building in the CLI crate.

Architecture:

- Each spec front end (OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf) parses into one intermediate representation in `spikard-codegen`: types, operations, parameters, security requirements, streams. Parsing uses maintained parsers; the hand-written Protobuf parser is replaced by `protox` and `prost-reflect`.
- Each language back end renders the representation through templates. One escaping module per language provides identifier, string literal, comment and docstring contexts, and no template writes a spec string any other way.
- `spikard-cli` only parses arguments and calls `spikard-codegen`.

Regeneration contract:

- Output is a project tree with two kinds of file. Generated files (types, validators, route table, client, test scaffolds) carry a header and are overwritten on every run. User-owned files (handler implementations) are created once and never overwritten.
- Generated routes call user handlers through a typed interface, so a spec change that the handlers do not satisfy fails the host language's type check or the generated tests.
- A `spikard.toml` in the project records spec paths, language, output layout and options, so `spikard generate` with no arguments reproduces the tree.
- `--check` exits non-zero when the tree is stale, `--diff` prints what would change, and output is byte-identical across runs and platforms.

Validation of generated output moves out of the generate path: `spikard generate` never shells out. `spikard doctor` and the project's own CI run the language toolchains.

Guaranteed matrix at 1.0:

| Input | Output | Languages |
| --- | --- | --- |
| OpenAPI 3.0 and 3.1 | Types, validators, routes, handler interfaces, security wiring, typed client, test scaffold | Rust, Python, TypeScript, Ruby |
| AsyncAPI 3.0 (WebSocket, SSE) | Types, handlers, test scaffold | Rust, Python, TypeScript, Ruby |
| OpenRPC | Types, method handlers | Rust, Python, TypeScript, Ruby |

The PHP and Elixir back ends, and GraphQL, Protobuf and SQL to HTTP generation, ship as previews outside the stability policy; the SQL path either gains handler generation or is described as schema extraction only.

This record supersedes ADR 0004 when accepted and amends the parser choice in ADR 0010.

### Consequences

- Good, because the installed tool works anywhere and regeneration is safe to run in CI.
- Good, because agents can run `generate`, edit only handler files and rerun without conflict.
- Bad, because the back ends are rewritten onto templates.
- Bad, because the output layout changes for every existing user of `generate`.

### Confirmation

Snapshot tests cover every cell of the guaranteed matrix. A corpus of adversarial specs asserts that the generated syntax tree contains exactly the expected declarations. A CI job generates a project per cell and builds and tests it against the published-layout packages, not stubs. A determinism test generates twice and compares bytes. An installed-binary test runs `generate` in a container with no language toolchain.

## Pros and Cons of the Options

### A shared intermediate representation in `spikard-codegen` with templates, a generated and user-owned file split, and a guaranteed matrix

- Good, because adding a language or a spec format becomes one back end or one front end.
- Bad, because it is a rewrite.

### Harden the existing generators in place

- Good, because output stays familiar.
- Bad, because escaping, determinism and the file split would each need fixing thirty times.

### Delegate to external generators and keep only route wiring

- Good, because less code to own.
- Bad, because external generators do not target spikard's handler contract, and installing them is the toolchain dependency this record removes.

## More Information

- ADR 0004 (to be superseded), ADR 0010 (parser choice amended), ADR 0027, ADR 0030, ADR 0033.
- Tracking epic: [#320](https://github.com/Goldziher/spikard/issues/320).
