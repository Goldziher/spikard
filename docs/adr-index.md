# Architecture Decision Records

The decision log lives in `docs/adr/` as [MADR 4](https://adr.github.io/madr/) records, checked by
[adrlint](https://github.com/Goldziher/adrlint) (`.adrlint.toml`).

- Create a record with `adrlint new "<title>"`; it takes the next number. Do not copy an older record.
- An accepted record is immutable once locked in `adrlint.lock`. Change a decision with a new record
  that sets `amends: ["NNNN"]` or `supersedes: "NNNN"`; never edit the accepted text.
- Before committing: `adrlint lint`, then `adrlint lock` for newly accepted records, and add the row below.

Records 0001 to 0024 predate MADR and were converted mechanically: where a record named no
alternatives, its Considered Options lists only the option it documented.

| ADR | Title | Status | Date |
| --- | --- | --- | --- |
| [0001](adr/0001-architecture-and-principles.md) | Architecture and Principles | accepted | 2025-11-20 |
| [0002](adr/0002-runtime-and-middleware.md) | HTTP Runtime and Middleware Pipeline | accepted | 2025-11-20 |
| [0003](adr/0003-validation-and-fixtures.md) | Validation and Fixture Source of Truth | accepted | 2025-11-20 |
| [0004](adr/0004-code-generation.md) | Code Generation Architecture | accepted | 2024-12-28 |
| [0005](adr/0005-lifecycle-hooks.md) | Lifecycle Hooks | accepted | 2025-11-20 |
| [0006](adr/0006-streaming-and-async-protocols.md) | Streaming, SSE, and WebSockets | accepted | 2025-11-20 |
| [0007](adr/0007-observability-and-otel.md) | Observability and OpenTelemetry | accepted | 2025-11-20 |
| [0008](adr/0008-dependency-injection.md) | Dependency Injection System | accepted | 2025-11-23 |
| [0009](adr/0009-panic-shielding.md) | Panic Shielding | accepted | 2025-12-03 |
| [0010](adr/0010-protobuf-grpc-code-generation.md) | Protobuf/gRPC Code Generation Architecture | accepted | 2025-12-31 |
| [0011](adr/0011-grpc-ffi-bindings-strategy.md) | gRPC FFI Bindings Strategy | accepted | 2025-12-31 |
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
