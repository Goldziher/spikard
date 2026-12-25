---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Version the CLI and MCP server as a machine interface

## Context and Problem Statement

Agents drive Spikard through `spikard` on the command line and through its development MCP server, and neither is designed for a machine. The CLI has no JSON output, prints progress to stdout, exits 1 for every failure, and gives `--lang` and `--output` different meanings per subcommand. It has no dry run, and `init` refuses an existing directory. The MCP server's thirteen tools resolve paths against the server's working directory, overwrite silently, are all annotated as non-destructive, return every failure as an internal error with one line of text, and leave most parameters undescribed; library code prints to stdout, which corrupts the stdio transport; the HTTP transport has no authentication. The scaffolds and the `features` command emit wrong package coordinates. What contract do these tools offer at 1.0?

## Decision Drivers

- An agent must be able to decide what to do next from the tool's output alone.
- The two front ends must not disagree: same operations, same options, same results.
- A connected model must not be able to write outside the project it was started in.

## Considered Options

- One operation layer with two front ends, a JSON contract and a confined workspace
- Fix the listed defects individually
- Drop the MCP server and keep only the CLI

## Decision Outcome

Chosen option: "One operation layer with two front ends, a JSON contract and a confined workspace", because the disagreements between CLI and MCP come from implementing each operation twice.

- **One layer.** Every operation (init, generate, check, validate, tools export, doctor, features) is a function in a library crate taking a typed request and returning a typed result. The CLI and the MCP server are thin adapters; an MCP tool exists for an operation if and only if a CLI command does.
- **CLI contract.** `--format json` on every command writes one JSON document to stdout that matches a published schema; diagnostics go to stderr through `tracing`, honouring `RUST_LOG`. Exit codes are distinct for usage error, invalid input, stale output (`--check`), write conflict and internal error. Flags mean the same thing everywhere: `--lang`, `--out` (always a directory), `--dry-run`, `--diff`, `--check`, `--force`. Nothing prompts.
- **Workspace confinement.** Both front ends resolve every path against a project root (the directory holding `spikard.toml`, or an explicit `--root`) and refuse paths outside it. Existing user-owned files are never overwritten (ADR 0032).
- **MCP contract.** Tool parameters are described and use enumerations for closed sets. Tools declare output schemas. Write tools are annotated destructive where they overwrite. Errors are structured: a code, a message, the offending location in the spec and a suggested fix. A tool returns the explanation and fix for an error code (ADR 0029). The HTTP transport binds to loopback and requires a bearer token.
- **Scaffolds.** `spikard init` works in an existing directory, is atomic, uses the canonical package coordinates from one table shared with the docs, and writes an `AGENTS.md` and an MCP client configuration for the project.
- **Distribution.** The binary is installable without a Rust toolchain: prebuilt binaries on the GitHub release, through `cargo binstall`, Homebrew and an npm package. The agent plugin launches that binary.

The JSON schemas, exit codes and MCP tool schemas are a stable surface under ADR 0027.

### Consequences

- Good, because agents get the same structured answer from either front end.
- Good, because a confined root makes the MCP server safe to leave connected.
- Bad, because the CLI's human output and several flags change before 1.0.
- Bad, because tools that serve only this repository's own test generation leave the public tool list.

### Confirmation

Schema snapshot tests cover every command's JSON output and every MCP tool. Each MCP tool has a test over the real stdio transport that parses every stdout line as protocol JSON. A confinement test attempts writes outside the root through both front ends. A parity test asserts the CLI and MCP produce byte-identical trees for the same request. The crate drops `#![allow(warnings)]` and denies the print lints outside the adapters.

## Pros and Cons of the Options

### One operation layer with two front ends, a JSON contract and a confined workspace

- Good, because parity is structural.
- Bad, because the CLI crate is reorganised.

### Fix the listed defects individually

- Good, because each fix is small.
- Bad, because nothing stops the two front ends drifting again.

### Drop the MCP server and keep only the CLI

- Good, because one surface to maintain.
- Bad, because MCP clients get typed tools and schemas that a shell command cannot provide.

## More Information

- ADR 0027, ADR 0030, ADR 0031 (the runtime agent surface, a different thing), ADR 0032.
- Tracking epic: [#321](https://github.com/Goldziher/spikard/issues/321).
