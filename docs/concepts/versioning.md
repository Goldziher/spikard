# Versioning and stability

This page states what a Spikard version number promises. The policy comes from
[ADR 0027](../adr/0027-freeze-the-public-api-surface-under-a-stability-policy.md) (surfaces) and
[ADR 0026](../adr/0026-tier-the-language-bindings-for-v1-0-0.md) (binding tiers).

!!! warning "Not in force yet"

    The policy takes effect at 1.0.0. No surface below is stable today: a surface becomes stable only when its
    check runs in the required CI workflow. The table below says which checks run today.
    [#147](https://github.com/Goldziher/spikard/issues/147) tracks the rest.

## Before 1.0.0

A 0.x version carries no compatibility promise. Expect breaking changes between 0.x releases, pin an exact
version, and read the [changelog](../changelog.md) before upgrading.

## From 1.0.0

Version numbers follow [Semantic Versioning 2.0](https://semver.org/):

- **MAJOR**: a breaking change to a covered surface.
- **MINOR**: additions that do not break a covered surface, and deprecations.
- **PATCH**: fixes that do not change a covered surface.

### Covered surfaces

Each surface has one rule and one check. The last column says how much of that check runs today.

| Surface | Rule | Check | State of the check |
| --- | --- | --- | --- |
| Rust crates `spikard`, `spikard-core`, `spikard-http` | Semver. Config structs and public enums are `#[non_exhaustive]`; errors are enums, never `String`. | `cargo semver-checks` against the last release | Runs on pull requests: `mise run rust:semver`. Before 1.0.0, the `breaking-change` label lets a break through. `mise run rust:api:check` fails on a new public struct or enum without `#[non_exhaustive]`; `exhaustive.baseline` next to each snapshot lists the ones that still lack it ([#168](https://github.com/Goldziher/spikard/issues/168)). |
| Third-party types in those crates | Only `http`, `bytes`, `serde_json` and `tower` service traits appear in stable signatures. Others are wrapped, or exposed behind an `unstable-*` feature. | Public-API snapshot test that fails on a foreign path | Runs on pull requests: `mise run rust:api:check`. The foreign paths that existed when the check was added are listed in `foreign-paths.baseline` next to each snapshot, and [#170](https://github.com/Goldziher/spikard/issues/170) removes them. |
| Tier 1 binding APIs | Semver on exported names and signatures. | Export snapshot per binding, compared in CI | Runs on pull requests with the package tests: `packages/python/tests/test_public_api.py`, `crates/spikard-node/tests/public-api.test.mjs` and `packages/ruby/spec/spikard/public_api_spec.rb`. The Python snapshot has signatures only for the exports written by hand. [#147](https://github.com/Goldziher/spikard/issues/147) and [#231](https://github.com/Goldziher/spikard/issues/231) track the rest. |
| C ABI (`spikard-ffi`) | Layouts and signatures of the functions that the [C ABI](#c-abi) guarantee covers change only in a major version. New functions arrive in minor versions. | Header drift check, and an ABI-version test in a C smoke test | Runs on pull requests that change the C ABI: `mise run rust:ffi:check` compares the header copies, and the parameter counts that Java and C# declare for the functions that take `context_free`, and `mise run rust:ffi:test` runs `crates/spikard-ffi/tests/smoke.c`. Neither compares the signatures with the last release. |
| CLI and MCP server | Flags, exit codes, `--format json` output, and MCP tool input and output schemas follow semver. | Schema snapshot tests | Runs with the Rust tests: `crates/spikard-cli/tests/cli_json_output.rs` for the exit codes and the JSON output, and `crates/spikard-cli/tests/snapshots/mcp_tools.json` for the MCP schemas. No snapshot covers the flags. |
| Generated projects | The layout of guaranteed output and the `spikard.toml` schema follow semver. | Code generation snapshot tests | Runs with the Rust tests: `crates/spikard-cli/tests/determinism.rs` compares a hash of every file that its list of generator runs writes (`spikard init` is not one of them), and `crates/spikard-cli/tests/project_file.rs` compares the `spikard.toml` schema. [#339](https://github.com/Goldziher/spikard/issues/339) tracks snapshots for every guaranteed language and protocol. |

A deliberate breaking change must fail each check once before this page calls the surface stable.

### Exemptions

- Items under a `__private` module exist for the generated bindings and are exempt from semver
  ([#179](https://github.com/Goldziher/spikard/issues/179) introduces the module).
- Items behind an `unstable-*` Cargo feature may change in any release.
- `spikard-codegen`, `spikard-graphql`, the binding crates, `spikard-alef`, `spikard-alef-ext` and
  `spikard-e2e-http` are preview or internal. `spikard-graphql` stays below 1.0; see
  [version lockstep](#version-lockstep).
- gRPC and GraphQL are previews in the Rust crates only
  ([ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md)). The `grpc` module of
  `spikard-http` needs the feature `unstable-grpc`.
- The items that name axum types need the feature `unstable-axum`, and the typed schema methods of `RouteBuilder`
  need `unstable-schemars`.

### Cargo features

Cargo features are additive: a feature may add items, but may not change a type, a field or an arity.
`mise run rust:api:check` fails when an item of the default features is missing with all features.

One feature exists today: `jwks` fetches the public keys of a JWT issuer from a JWKS URL. It is on by default in
`spikard`, and off by default in `spikard-http`. `spikard-core` and `spikard-graphql` declare no feature.

### Minimum supported Rust version

The minimum is Rust {{ minimum.rust }}, declared as `rust-version` in the workspace manifest. A CI job builds the published crates
on that toolchain. From 1.0.0 the minimum rises only in a minor release, and never to a toolchain less than six
months old.

### C ABI

The C ABI has a version of its own, an integer that starts at 1:

- `SPIKARD_ABI_VERSION` in `spikard.h` is the version a program was compiled for.
- `spikard_abi_version()` is the version of the library that was loaded.

Compare the two before any other call and stop when they differ. The Go, Java and C# bindings do this when they load
the library. Zig runs no code at that point, so call `spikard.checkAbiVersion()` before you use the library.
`SPIKARD_VERSION`, `SPIKARD_VERSION_MAJOR`, `SPIKARD_VERSION_MINOR` and `SPIKARD_VERSION_PATCH` name the release of the
header.

The ABI version goes up by one when a release:

- removes or renames a function, or changes its parameters, its return type or the signature of a callback,
- changes the size, the fields or the field order of a struct,
- changes the meaning of an error code or the value of an enum member,
- changes who frees a value, or how long a pointer or a callback context must stay valid.

It stays the same when a release adds a function, an error code or a macro, or fixes a bug behind an unchanged
signature. A program must therefore accept error codes it does not know. A shared library can replace an older one
without a rebuild only if it has the same ABI version.

Before 1.0.0, any release can change the ABI version. From 1.0.0, the guarantee covers the functions that the Tier 2
core feature set needs. For those functions it overrides the Tier 2 row below, although the C FFI package itself is
Tier 2:

- A change that raises the ABI version needs a MAJOR version.
- A new function needs a MINOR version. A PATCH version adds, changes and removes none.

Other functions can still change in any release.

## Binding tiers

A binding's tier sets its promise from 1.0.0.

| Tier | Bindings | Promise | Published version |
| --- | --- | --- | --- |
| 1: stable | {{ tier.1 }} | Semver from 1.0.0 | The workspace version |
| 2: preview | {{ tier.2 }} | May break in any release, with a changelog entry; the C ABI rules above still apply | A pre-release of the workspace version, except from a release tag |
| 3: experimental | {{ tier.3 }} | None | A pre-release of the workspace version, except from a release tag |

Some registries read the version from the release tag, so a package there has the workspace version whatever its tier. The
[support matrix](../reference/support-matrix.md#bindings) names them.

A binding moves up a tier through a pull request that shows every criterion of the higher tier met in CI.

## MCP protocol revision

The [Model Context Protocol](https://modelcontextprotocol.io/specification) is published in dated revisions, and a
client names the one it speaks. The supported revision is `2026-07-28`. It is the constant
`spikard_http::mcp::PROTOCOL_REVISION`, pinned by
[ADR 0031](../adr/0031-expose-every-spikard-app-to-agents-through-mcp-and-tool-schemas.md).

| Spikard | Supported revision |
| --- | --- |
| 1.0 | `2026-07-28` |

Only one revision is served: the newest that Spikard supports. There is no support for earlier revisions, and none
for their `initialize` handshake.

### Upgrades

- A newer revision is adopted in a minor or major release, never in a patch release. It replaces the one before: a
  client that speaks only the old revision is no longer served. The table above gets a row, and the
  [changelog](../changelog.md) an entry. This removal is not a breaking change in the sense of the
  [covered surfaces](#covered-surfaces).
- If the new revision changes the input or output schema of a tool, that entry says so. A change that breaks a client
  of a tool needs a major release, like every break of a [covered surface](#covered-surfaces).

### Earlier and newer revisions

The MCP server of the CLI, `spikard mcp`, answers a client as follows:

| The client names | Outcome |
| --- | --- |
| `2026-07-28` in the `_meta` of a request | The server serves the request. Its discovery answer lists only this revision. |
| Another revision in the `_meta` of a request | Error `-32022`. Its `data.supported` is `["2026-07-28"]`. |
| Any revision in `initialize` | The same error. Over stdio, the server then stops if the handshake was its first message. |

Over HTTP, a request also names its revision in the `MCP-Protocol-Version` header, and there are no sessions.

Applications cannot serve MCP yet ([#322](https://github.com/Goldziher/spikard/issues/322) tracks it). Their
endpoint will serve only the same revision, as
[ADR 0049](../adr/0049-serve-only-the-newest-mcp-protocol-revision.md) records.

## Deprecation

An item is deprecated for at least one minor release, with a migration note, before the next major release removes
it.

Example: an item deprecated in 1.3 still works in every later 1.x release and can be removed in 2.0.

## Version lockstep

Every binding package is built from one workspace version, the one in the root `Cargo.toml`. Patch releases follow
the same rule: no binding has a version number of its own.

The preview crate `spikard-graphql` is the exception. It has the workspace version while that is 0.x, and stays
below 1.0 after that. From 1.0.0-rc.1 on, its version is derived: 1.0.0-rc.1 becomes 0.100.0-rc.1, and 1.2.3 becomes
0.102.3. `mise run version:sync` writes that number.

The other packages publish every version before 1.0.0, and every release candidate, unchanged. From 1.0.0, Tier 1
packages publish the workspace version as is. Tier 2 and Tier 3 packages add a pre-release marker: 1.2.3 becomes
`1.2.3-rc.100`, which sorts after every release candidate and before 1.2.3. Most package managers install it only when
you name the version. The C FFI, PHP and Swift packages take their version from the Git tag and carry no marker.
`tier` in `alef.toml` sets the tier of a binding.

These manifests carry the workspace version. `mise run docs:check` fails when one of them, or `README.md`,
`packages/kotlin/build.gradle.kts` or `examples/java/pom.xml`, names another version. CI does not run it yet; the release
workflow checks the last three.

| Package | Manifest |
| --- | --- |
| Rust crates | `crates/spikard/Cargo.toml` (inherits the workspace version) |
| Python | `packages/python/pyproject.toml` |
| TypeScript/Node | `crates/spikard-node/package.json` |
| Ruby | `packages/ruby/spikard.gemspec` |
| Elixir | `packages/elixir/mix.exs` |
| Java | `packages/java/pom.xml` |
| C# | `packages/csharp/Spikard/Spikard.csproj` |
| Dart | `packages/dart/pubspec.yaml` |
| Zig | `packages/zig/build.zig.zon` |
| WebAssembly | `crates/spikard-wasm/package.json` |
| C FFI | `crates/spikard-ffi/Cargo.toml` (inherits the workspace version) |

`packages/php/composer.json`, `packages/go/go.mod` and `packages/swift/Package.swift` hold no version, because
those registries read it from a git tag. For Go that tag is `packages/go/vX.Y.Z`: the module is
`github.com/Goldziher/spikard/packages/go`, and the repository root is no module. From version 2, Go requires the major
version as a `/vN` suffix of the module path.

## Supported versions

Before 1.0.0, only the latest 0.x minor receives fixes, as a new patch release. From 1.0.0:

- The latest 1.x minor receives fixes.
- The previous minor receives security fixes for six months.
- 0.x is unsupported.

There is no fixed release cadence. The
[security policy](https://github.com/Goldziher/spikard/blob/main/SECURITY.md) says how to report a vulnerability and
what happens after a report.
