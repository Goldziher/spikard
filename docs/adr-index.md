# Architecture Decision Records

The decision log lives in `docs/adr/` as [MADR 4](https://adr.github.io/madr/) records, checked by
[adrlint](https://github.com/Goldziher/adrlint) (`.adrlint.toml`).

- Create a record with `adrlint new "<title>"`; it takes the next number. Do not copy an older record.
- An accepted record is immutable once locked in `adrlint.lock`. Change a decision with a new record
  that sets `amends: ["NNNN"]` or `supersedes: "NNNN"`; never edit the accepted text.
- Before committing: `adrlint lint`, then `adrlint lock` for newly accepted records, and add the row below.

Records 0001 to 0024 predate MADR and were converted mechanically: where a record named no
alternatives, its Considered Options lists only the option it documented.

Records 0025 to 0039 are the v1.0.0 design; start with [0025](adr/0025-define-the-v1-0-0-release-scope-and-exit-criteria.md).

| ADR | Title | Status | Date |
| --- | --- | --- | --- |
| [0001](adr/0001-architecture-and-principles.md) | Architecture and Principles | accepted | 2025-11-20 |
| [0002](adr/0002-runtime-and-middleware.md) | HTTP Runtime and Middleware Pipeline | superseded by [0028](adr/0028-define-the-request-pipeline-order.md) | 2025-11-20 |
| [0003](adr/0003-validation-and-fixtures.md) | Validation and Fixture Source of Truth | accepted | 2025-11-20 |
| [0004](adr/0004-code-generation.md) | Code Generation Architecture | superseded by [0032](adr/0032-rebuild-code-generation-on-a-shared-ir-with-a-regeneration-contract.md) | 2024-12-28 |
| [0005](adr/0005-lifecycle-hooks.md) | Lifecycle Hooks | superseded by [0028](adr/0028-define-the-request-pipeline-order.md) | 2025-11-20 |
| [0006](adr/0006-streaming-and-async-protocols.md) | Streaming, SSE, and WebSockets | superseded by [0037](adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) | 2025-11-20 |
| [0007](adr/0007-observability-and-otel.md) | Observability and OpenTelemetry | superseded by [0038](adr/0038-scope-observability-for-v1-0-0.md) | 2025-11-20 |
| [0008](adr/0008-dependency-injection.md) | Dependency Injection System | accepted | 2025-11-23 |
| [0009](adr/0009-panic-shielding.md) | Panic Shielding | accepted | 2025-12-03 |
| [0010](adr/0010-protobuf-grpc-code-generation.md) | Protobuf/gRPC Code Generation Architecture | accepted | 2025-12-31 |
| [0011](adr/0011-grpc-ffi-bindings-strategy.md) | gRPC FFI Bindings Strategy | superseded by [0037](adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) | 2025-12-31 |
| [0012](adr/0012-grpc-testing-infrastructure.md) | gRPC Testing Infrastructure | accepted | 2025-12-31 |
| [0013](adr/0013-graphql-http-integration.md) | GraphQL HTTP Integration | accepted | 2025-12-27 |
| [0014](adr/0014-service-toolbox-crate-layering.md) | Service Toolbox Crate Layering | proposed | 2026-05-24 |
| [0015](adr/0015-application-runtime-and-consumers.md) | Application Runtime and Consumer Model | proposed | 2026-05-24 |
| [0016](adr/0016-storage-opendal.md) | Storage Subsystem (Apache OpenDAL) | proposed | 2026-05-24 |
| [0017](adr/0017-message-brokers-and-feature-flags.md) | Message Brokers and Feature-Flag Strategy | proposed | 2026-05-24 |
| [0018](adr/0018-task-queue-and-scheduler.md) | Distributed Task Queue and Scheduler | proposed | 2026-05-24 |
| [0019](adr/0019-caching.md) | Caching Subsystem | proposed | 2026-05-24 |
| [0020](adr/0020-database-access-and-pooling.md) | Database Access and Connection Pooling | proposed | 2026-05-24 |
| [0021](adr/0021-telemetry-for-services.md) | Telemetry for Service Subsystems | proposed | 2026-05-24 |
| [0022](adr/0022-hybrid-service-testing.md) | Hybrid Cross-Language Testing for Service Subsystems | proposed | 2026-05-24 |
| [0023](adr/0023-cloudevents-handlers.md) | CloudEvents Handlers | proposed | 2026-05-24 |
| [0024](adr/0024-wasm-e2e-is-contract-testing.md) | The WASM e2e suite is contract testing, not binding e2e | accepted | 2026-08-13 |
| [0025](adr/0025-define-the-v1-0-0-release-scope-and-exit-criteria.md) | Define the v1.0.0 release scope and exit criteria | accepted | 2026-12-24 |
| [0026](adr/0026-tier-the-language-bindings-for-v1-0-0.md) | Tier the language bindings for v1.0.0 | accepted | 2026-12-24 |
| [0027](adr/0027-freeze-the-public-api-surface-under-a-stability-policy.md) | Freeze the public API surface under a stability policy | accepted | 2026-12-24 |
| [0028](adr/0028-define-the-request-pipeline-order.md) | Define the request pipeline order | accepted | 2026-12-24 |
| [0029](adr/0029-adopt-one-handler-contract-and-one-rfc-9457-error-model.md) | Adopt one handler contract and one RFC 9457 error model | accepted | 2026-12-24 |
| [0030](adr/0030-ship-secure-defaults-and-reject-unsafe-configuration.md) | Ship secure defaults and reject unsafe configuration | accepted | 2026-12-24 |
| [0031](adr/0031-expose-every-spikard-app-to-agents-through-mcp-and-tool-schemas.md) | Expose every Spikard app to agents through MCP and tool schemas | accepted | 2026-12-24 |
| [0032](adr/0032-rebuild-code-generation-on-a-shared-ir-with-a-regeneration-contract.md) | Rebuild code generation on a shared IR with a regeneration contract | accepted | 2026-12-24 |
| [0033](adr/0033-version-the-cli-and-mcp-server-as-a-machine-interface.md) | Version the CLI and MCP server as a machine interface | accepted | 2026-12-24 |
| [0034](adr/0034-count-only-suites-that-exercise-the-binding-as-e2e.md) | Count only suites that exercise the binding as e2e | accepted | 2026-12-24 |
| [0035](adr/0035-restore-benchmarks-as-an-in-repo-gate-and-an-external-comparison-suite.md) | Restore benchmarks as an in-repo gate and an external comparison suite | accepted | 2026-12-24 |
| [0036](adr/0036-verify-releases-before-publishing-and-define-the-platform-matrix.md) | Verify releases before publishing and define the platform matrix | accepted | 2026-12-24 |
| [0037](adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) | Scope the streaming and RPC protocols for v1.0.0 | accepted | 2026-12-24 |
| [0038](adr/0038-scope-observability-for-v1-0-0.md) | Scope observability for v1.0.0 | accepted | 2026-12-24 |
| [0039](adr/0039-source-documentation-from-compiled-examples.md) | Source documentation from compiled examples | accepted | 2026-12-24 |
| [0040](adr/0040-gate-pull-requests-on-callgrind-instruction-counts.md) | Gate pull requests on callgrind instruction counts | proposed | 2026-12-25 |
| [0041](adr/0041-keep-sql-to-http-as-schema-extraction.md) | Keep SQL to HTTP as schema extraction | accepted | 2026-12-25 |
| [0042](adr/0042-require-java-25-without-preview-features.md) | Require Java 25 without preview features | proposed | 2026-12-25 |
| [0043](adr/0043-limit-open-server-connections-by-default.md) | Limit open server connections by default | proposed | 2026-12-30 |
| [0044](adr/0044-require-explicit-origins-for-cross-origin-websockets.md) | Require explicit origins for cross-origin WebSockets | proposed | 2026-12-30 |
| [0045](adr/0045-publish-the-php-library-from-a-read-only-split-repository.md) | Publish the PHP library from a read-only split repository | accepted | 2026-12-31 |
| [0046](adr/0046-count-the-c-smoke-test-with-the-go-and-csharp-suites-for-the-c-abi.md) | Count the C smoke test with the Go and C# suites for the C ABI | proposed | 2026-12-31 |
| [0047](adr/0047-link-the-go-native-library-dynamically-only.md) | Link the Go native library dynamically only | accepted | 2026-12-31 |
| [0048](adr/0048-restate-the-code-references-of-the-pre-1-0-decisions.md) | Restate the code references of the pre-1.0 decisions | accepted | 2026-12-31 |
| [0049](adr/0049-serve-only-the-newest-mcp-protocol-revision.md) | Serve only the newest MCP protocol revision | accepted | 2027-01-01 |
| [0050](adr/0050-keep-one-fixture-tree-under-fixtures-and-spec-inputs-under-specs.md) | Keep one fixture tree under fixtures and spec inputs under specs | proposed | 2027-01-01 |
