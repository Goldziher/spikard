# Roadmap

The next goal is Spikard 1.0.0: a small surface where a test backs every claim. This page follows
[ADR 0025](adr/0025-define-the-v1-0-0-release-scope-and-exit-criteria.md);
[#132](https://github.com/Goldziher/spikard/issues/132) tracks the release. The
[migration guide to v1.0](migration/v0.x-to-v1.0.md) collects the breaking changes as they land.

Each item has one of three statuses:

- **Shipped**: the code is in the repository and has a test or an example; [Features](features.md) says which. It is not
  covered by a stability promise before 1.0.0 (see [Versioning and stability](concepts/versioning.md)).
- **In progress**: the item belongs to phase 0 or 1, the current phases.
- **Planned**: the item belongs to a later phase or to a release after 1.0.0. It does not exist yet, or not in the
  form described.

## Shipped

[Features](features.md) lists every shipped feature with its test or example. The epics below hold what each one
still needs for 1.0.0.

| Item | Status | Remaining work |
| --- | --- | --- |
| Rust HTTP runtime: routing, validation, middleware, auth, hooks, dependency injection | Shipped | [#146](https://github.com/Goldziher/spikard/issues/146) |
| WebSocket and Server-Sent Events in the Rust crates | Shipped | [#148](https://github.com/Goldziher/spikard/issues/148) |
| Route registration with JSON handlers in Python, TypeScript/Node and Ruby | Shipped | [#213](https://github.com/Goldziher/spikard/issues/213) |
| Route registration with JSON handlers in PHP, Elixir, Go and Java | Shipped | [#214](https://github.com/Goldziher/spikard/issues/214) |
| Code generation from the `spikard` command line | Shipped | [#320](https://github.com/Goldziher/spikard/issues/320) |
| Development MCP server in the CLI | Shipped | [#321](https://github.com/Goldziher/spikard/issues/321) |

For the bindings, the evidence is an example or a harness app. The e2e suites do not yet show that
every binding works ([#212](https://github.com/Goldziher/spikard/issues/212)).

## In progress

| Item | Status | Tracking |
| --- | --- | --- |
| Fixes for the private security advisories from the December 2026 audit | In progress | [#136](https://github.com/Goldziher/spikard/issues/136) |
| Green, required CI on `main`, and a release pipeline that verifies every artifact before it publishes any | In progress | [#279](https://github.com/Goldziher/spikard/issues/279) |
| Correction of false claims in the README, docs and agent files | In progress | [#374](https://github.com/Goldziher/spikard/issues/374) |
| E2E suites that exercise the real binding, and labels on the suites that do not | In progress | [#212](https://github.com/Goldziher/spikard/issues/212) |

## Planned for 1.0.0

| Item | Status | Tracking |
| --- | --- | --- |
| One request pipeline, one handler contract and one RFC 9457 error model ([ADR 0028](adr/0028-define-the-request-pipeline-order.md), [ADR 0029](adr/0029-adopt-one-handler-contract-and-one-rfc-9457-error-model.md)) | Planned | [#146](https://github.com/Goldziher/spikard/issues/146) |
| Stability policy over the Rust API, binding APIs, the C ABI, the CLI and the MCP tool schemas ([ADR 0027](adr/0027-freeze-the-public-api-surface-under-a-stability-policy.md)) | Planned | [#147](https://github.com/Goldziher/spikard/issues/147) |
| SSE, WebSocket and JSON-RPC in the 1.0.0 guarantee; gRPC and GraphQL as Rust-only previews ([ADR 0037](adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md)) | Planned | [#148](https://github.com/Goldziher/spikard/issues/148) |
| Spans, metrics and health endpoints ([ADR 0038](adr/0038-scope-observability-for-v1-0-0.md)) | Planned | [#149](https://github.com/Goldziher/spikard/issues/149) |
| Secure defaults, and startup errors for unsafe configuration ([ADR 0030](adr/0030-ship-secure-defaults-and-reject-unsafe-configuration.md)) | Planned | [#278](https://github.com/Goldziher/spikard/issues/278) |
| Full feature set in Python, TypeScript/Node and Ruby ([ADR 0026](adr/0026-tier-the-language-bindings-for-v1-0-0.md)) | Planned | [#213](https://github.com/Goldziher/spikard/issues/213) |
| Core feature set in PHP, Elixir, Go, Java, Kotlin, C# and the C FFI, as previews | Planned | [#214](https://github.com/Goldziher/spikard/issues/214) |
| Experimental labels and working installs for Swift, Dart, Zig, WebAssembly and Kotlin-Android | Planned | [#215](https://github.com/Goldziher/spikard/issues/215) |
| Code generation with a guaranteed spec and language matrix, and safe regeneration ([ADR 0032](adr/0032-rebuild-code-generation-on-a-shared-ir-with-a-regeneration-contract.md)) | Planned | [#320](https://github.com/Goldziher/spikard/issues/320) |
| CLI and MCP server as a versioned machine interface ([ADR 0033](adr/0033-version-the-cli-and-mcp-server-as-a-machine-interface.md)) | Planned | [#321](https://github.com/Goldziher/spikard/issues/321) |
| Application routes served as MCP tools ([ADR 0031](adr/0031-expose-every-spikard-app-to-agents-through-mcp-and-tool-schemas.md)) | Planned | [#322](https://github.com/Goldziher/spikard/issues/322) |
| Documentation sourced from compiled examples ([ADR 0039](adr/0039-source-documentation-from-compiled-examples.md)) | Planned | [#374](https://github.com/Goldziher/spikard/issues/374) |
| Benchmarks as a pull request gate, and published binding-overhead results ([ADR 0035](adr/0035-restore-benchmarks-as-an-in-repo-gate-and-an-external-comparison-suite.md)) | Planned | [#375](https://github.com/Goldziher/spikard/issues/375) |

## Phases

Each phase is a minor release and a gate for the next one. A phase does not start a public claim that it cannot
test.

| Phase | Release | Content | Status | Tracking |
| --- | --- | --- | --- | --- |
| 0. Patch | 0.17.x | Targeted fixes for the private security advisories, each with a reproducing test, published before anything else | In progress | [#136](https://github.com/Goldziher/spikard/issues/136) |
| 1. Truth | 0.18 | Green and required CI, no false claims, relabelled suites, e2e generator on behaviour fixtures | In progress | [#279](https://github.com/Goldziher/spikard/issues/279), [#374](https://github.com/Goldziher/spikard/issues/374), [#212](https://github.com/Goldziher/spikard/issues/212) |
| 2. Contract | 0.19 | Request pipeline, handler and wire contract, error model and secure defaults in the Rust core, with a freezable public surface | Planned | [#146](https://github.com/Goldziher/spikard/issues/146), [#147](https://github.com/Goldziher/spikard/issues/147), [#278](https://github.com/Goldziher/spikard/issues/278) |
| 3. Bindings | 0.20 | Tier 1 at the full feature set through real-binding e2e; Tier 2 at its subset | Planned | [#213](https://github.com/Goldziher/spikard/issues/213), [#214](https://github.com/Goldziher/spikard/issues/214) |
| 4. Codegen and agents | 0.21 | Code generation rebuild, CLI and MCP machine interface, MCP serving from routes | Planned | [#320](https://github.com/Goldziher/spikard/issues/320), [#321](https://github.com/Goldziher/spikard/issues/321), [#322](https://github.com/Goldziher/spikard/issues/322) |
| 5. Release candidate | 1.0.0-rc | Benchmarks published, release rehearsed end to end, docs from compiled examples, API snapshots frozen | Planned | [#375](https://github.com/Goldziher/spikard/issues/375), [#279](https://github.com/Goldziher/spikard/issues/279), [#374](https://github.com/Goldziher/spikard/issues/374), [#147](https://github.com/Goldziher/spikard/issues/147) |

## Exit criteria for 1.0.0

1.0.0 will be tagged only when all of these hold on the release commit.

| Criterion | Status | Tracking |
| --- | --- | --- |
| No open issue has both `priority: p0` and the `v1.0.0` milestone, and no draft advisory from the December 2026 audit is unresolved | In progress | [#132](https://github.com/Goldziher/spikard/issues/132), [#136](https://github.com/Goldziher/spikard/issues/136) |
| Required status checks protect `main`, and they are green | In progress | [#279](https://github.com/Goldziher/spikard/issues/279) |
| Every Tier 1 binding passes the real-binding e2e suite for every fixture category in its feature set | Planned | [#212](https://github.com/Goldziher/spikard/issues/212), [#213](https://github.com/Goldziher/spikard/issues/213) |
| The [support matrix](reference/support-matrix.md) is generated from binding exports and test results, not written by hand | In progress | [#230](https://github.com/Goldziher/spikard/issues/230) |
| Every code block on the docs site and in package READMEs comes from an example that CI compiled and ran | Planned | [#374](https://github.com/Goldziher/spikard/issues/374) |
| `cargo semver-checks` and the per-binding API snapshots are in CI | Planned | [#147](https://github.com/Goldziher/spikard/issues/147) |
| A release candidate was published to every registry from one workflow run, with attestations, and the published-package tests installed it from the registries | Planned | [#279](https://github.com/Goldziher/spikard/issues/279) |
| CI for a pull request takes under one hour; mutation and fuzz runs are scheduled | Planned | [#313](https://github.com/Goldziher/spikard/issues/313) |
| The in-repository benchmark gate is a required check, and the binding-overhead results for the release candidate are published with the methodology | Planned | [#375](https://github.com/Goldziher/spikard/issues/375) |

## After 1.0.0

The service toolbox comes after 1.0.0 ([#133](https://github.com/Goldziher/spikard/issues/133)). None of its crates
exists yet, and ADRs [0014](adr/0014-service-toolbox-crate-layering.md) to
[0023](adr/0023-cloudevents-handlers.md) remain proposals.

| Item | Status | Tracking |
| --- | --- | --- |
| Application runtime that will run consumers, workers and schedulers with or without an HTTP server | Planned | [#88](https://github.com/Goldziher/spikard/issues/88) |
| Object storage on Apache OpenDAL | Planned | [#89](https://github.com/Goldziher/spikard/issues/89) |
| Message brokers behind Cargo features | Planned | [#90](https://github.com/Goldziher/spikard/issues/90) |
| Task queue and scheduler | Planned | [#91](https://github.com/Goldziher/spikard/issues/91) |
| In-memory and Redis cache | Planned | [#92](https://github.com/Goldziher/spikard/issues/92) |
| Database access and connection pooling | Planned | [#93](https://github.com/Goldziher/spikard/issues/93) |
| Telemetry for the service subsystems | Planned | [#94](https://github.com/Goldziher/spikard/issues/94) |
| CloudEvents handlers | Planned | [#95](https://github.com/Goldziher/spikard/issues/95) |
| Cross-language test harness for the service subsystems | Planned | [#96](https://github.com/Goldziher/spikard/issues/96) |
| gRPC handlers in host languages | Planned | [#194](https://github.com/Goldziher/spikard/issues/194) |
| GraphQL in the bindings with user-defined schemas | Planned | [#198](https://github.com/Goldziher/spikard/issues/198) |
| Cross-framework benchmark comparison suite | Planned | [#424](https://github.com/Goldziher/spikard/issues/424) |
