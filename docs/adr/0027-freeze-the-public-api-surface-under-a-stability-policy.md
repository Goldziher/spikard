---
status: proposed
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Freeze the public API surface under a stability policy

## Context and Problem Statement

`docs/concepts/versioning.md` promises semantic versioning, but the surface cannot be held to it. The four core crates have no `#[non_exhaustive]` type; `ServerConfig`, `Route`, `RouteMetadata` and `RequestData` are all-public structs built by literal; `axum::Router`, `axum::http`, `tonic::Status`, `async_graphql`, `jsonschema::Validator` and `schemars` types appear in public signatures; dozens of public functions return `Result<_, String>`; the `di` feature changes a field type and a function's arity; `rust-version` is 1.99 with no stated policy; the C ABI has no version export; and neither the CLI output nor the MCP tool schemas are treated as API. What is the stable surface at 1.0, and how is it enforced?

## Decision Drivers

- A breaking change must be caught by CI, not by a user.
- Upgrading axum, tonic or async-graphql must not be a spikard major release.
- Agents and scripts depend on CLI output and MCP schemas as much as on function signatures.

## Considered Options

- One policy over five surfaces, each with a mechanical check
- Semver on the Rust crates only
- Keep the current document and rely on review

## Decision Outcome

Chosen option: "One policy over five surfaces, each with a mechanical check", because a guarantee without a check has already drifted once.

The stable surfaces and their checks:

| Surface | Rule | Check |
| --- | --- | --- |
| Rust crates `spikard`, `spikard-core`, `spikard-http` | Semver. Config structs and public enums are `#[non_exhaustive]` and built through builders or `Default`. Errors are `thiserror` enums, never `String`. | `cargo semver-checks` against the last release |
| Third-party types | Only `http`, `bytes`, `serde_json` and `tower` service traits appear in stable signatures. axum, tonic, async-graphql, jsonschema and schemars types are wrapped, or exposed only behind an `unstable-*` feature. | A public-API snapshot test that fails on a foreign path |
| Tier 1 binding APIs | Semver on exported names and signatures. | A committed export snapshot per binding (`.pyi`, `.d.ts`, RBS, PHP stubs, typespecs), diffed in CI |
| C ABI (`spikard-ffi`) | `spikard_abi_version()` export. Layouts and signatures change only in a major version; new functions arrive in minors. | cbindgen header drift check and an ABI-version test in a C smoke test |
| CLI and MCP | Flags, exit codes, `--format json` output and MCP tool input and output schemas are versioned (ADR 0033). | Schema snapshot tests |

Further rules:

- Cargo features are additive. A feature may add items; it may not change a type, a field or an arity. `default` is documented and minimal.
- MSRV is Rust 1.99 at 1.0.0, stated in `Cargo.toml` and tested in CI. It is raised only in a minor release, and never to a toolchain less than six months old.
- The layout of generated projects and the `spikard.toml` schema (ADR 0032) are stable surfaces checked by the code generation snapshots.
- The C ABI guarantee covers the functions the Tier 2 core feature set needs (ADR 0026, 0029).
- Crates not listed above (`spikard-codegen`, `spikard-graphql`, the binding crates, `spikard-alef*`, `spikard-e2e-http`) are internal or preview and say so in their README; preview crates stay below 1.0.
- Deprecation: an item is deprecated for at least one minor release, with a migration note, before removal in the next major.
- Tier 2 and Tier 3 bindings follow ADR 0026 instead of this table.

`docs/concepts/versioning.md` is rewritten from this record; its current C ABI section contradicts its own semver definitions.

### Consequences

- Good, because dependency upgrades stop being breaking changes.
- Good, because the same policy covers what agents consume.
- Bad, because wrapping axum types removes the direct `attach_axum_router` escape hatch from the stable API; it moves behind `unstable-axum`.
- Bad, because builders replace struct literals in every binding and example, a one-time breaking change before 1.0.

### Confirmation

The checks in the table run in the required CI workflow. A deliberately breaking change in a scratch branch must fail each of them once before the policy is declared in force.

## Pros and Cons of the Options

### One policy over five surfaces, each with a mechanical check

- Good, because each rule has a failing-test counterpart.
- Bad, because five snapshot mechanisms need upkeep.

### Semver on the Rust crates only

- Good, because `cargo semver-checks` already exists.
- Bad, because most users arrive through a binding or the CLI.

### Keep the current document and rely on review

- Good, because it costs nothing.
- Bad, because the document already describes files and versions that do not exist.

## More Information

- ADR 0026, ADR 0029, ADR 0033.
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/), [cargo-semver-checks](https://github.com/obi1kenobi/cargo-semver-checks).
- Tracking epic: [#147](https://github.com/Goldziher/spikard/issues/147).
