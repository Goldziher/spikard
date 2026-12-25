---
status: proposed
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Define the v1.0.0 release scope and exit criteria

## Context and Problem Statement

Spikard is at 0.17.2 and describes itself as a Rust core with 14 bindings, six spec formats, an MCP server and a planned service toolbox. A full audit in December 2026 found that the verified surface is much smaller than the described one: every binding ships one working capability (an HTTP route with a JSON handler and per-route configuration), the generated e2e suites replay the fixture's expected response and so cannot detect a missing feature, most documentation examples call symbols that do not exist, a security review found defects that are tracked in private advisories, code generation covers six languages and only runs inside a Spikard checkout, and seven of the last eight publish runs failed. What does 1.0.0 promise, and what has to be true before it is tagged?

## Decision Drivers

- A 1.0 claim must be checkable: every feature named in the README has a test that fails when the feature is removed.
- The goal is a toolkit agents reach for: an agent must be able to read the docs, generate a service and get a correct, secure result without guessing.
- Maintainer capacity is small, so the stable surface must be small enough to keep true across bindings.
- The honest pre-1.0 framing recruits contributors; widening claims again would undo it.

## Considered Options

- Narrow and true: freeze a small verified surface, tier the bindings, defer the rest
- A 1.0 for the Rust crates plus Python and Node only
- Feature-complete 1.0: implement every documented feature in all 14 bindings first
- Rust-only 1.0: stabilise the Rust crates and leave every binding at 0.x

## Decision Outcome

Chosen option: "Narrow and true: freeze a small verified surface, tier the bindings, defer the rest", because it is the only option that produces a release whose claims are all tested within the capacity the project has.

### Scope

In scope for 1.0.0, each defined by its own record:

- The HTTP runtime: routing, request and response validation, the middleware set, auth, lifecycle hooks, dependency injection, graceful shutdown, a test client, OpenAPI generation, SSE and WebSocket (ADR 0028, 0029, 0030, 0037, 0038).
- Bindings in three tiers with different guarantees (ADR 0026).
- A stability policy covering the Rust API, binding APIs, the C ABI, the CLI and the MCP tool schemas (ADR 0027).
- Code generation with a guaranteed spec and language matrix and safe regeneration (ADR 0032, 0033).
- The agent surface: any Spikard app can serve its routes as MCP tools, and the project ships accurate agent-readable documentation (ADR 0031, 0039).
- Benchmarks, restored and gated (ADR 0035).
- A release pipeline that verifies every artifact before publishing any (ADR 0036).

Dependency injection keeps the design of ADR 0008 and fixtures that of ADR 0003; the test client, OpenAPI generation and how each binding declares schemas are specified by the handler contract (ADR 0029) and the cross-binding API specification it requires.

Out of scope, deferred to after 1.0.0:

- The service toolbox (ADR 0014 to 0023): application runtime, storage, messaging, tasks, cache, database, telemetry subsystem, CloudEvents. Those records stay proposed.
- gRPC handlers in host languages, GraphQL beyond the Rust crate, and SQL to HTTP handler generation. They ship as previews outside the stability policy (ADR 0037, 0032).

### Phases

Each phase is a minor release and a GitHub milestone gate; a phase does not start a public claim it cannot test.

0. Patch (0.17.x): targeted fixes for the private security advisories, each with a reproducing test, released and published before anything else. The structural redesigns that prevent the same defects follow in the phases below.
1. Truth (0.18): make CI green and required, delete or correct every false claim in the README, docs, parity matrix and agent files, relabel suites that do not exercise a binding, and revise the e2e generator to behaviour fixtures (ADR 0034) so that later phases can be verified.
2. Contract (0.19): the request pipeline, the handler and wire contract, the error model and secure defaults in the Rust core, with the public surface made freezable.
3. Bindings (0.20): Tier 1 bindings reach the full feature set through real-binding e2e; Tier 2 reaches its subset.
4. Codegen and agents (0.21): the code generation rebuild, the CLI and MCP machine interface, and MCP serving from routes.
5. Release candidate (1.0.0-rc): benchmarks published, release pipeline rehearsed end to end, documentation sourced from compiled examples, API snapshots frozen.

### Exit criteria

1.0.0 is tagged only when all of these hold on the release commit:

- No open issue carries both `priority: p0` and the `v1.0.0` milestone, and no draft security advisory from the December 2026 audit is unresolved.
- Required status checks protect `main`, and they are green.
- Every Tier 1 binding passes the real-binding e2e suite for every fixture category in its feature set (ADR 0034).
- The feature parity matrix is generated from binding exports and test results, not written by hand.
- Every code block on the docs site and in package READMEs comes from an example that CI compiled and ran (ADR 0039).
- `cargo semver-checks` and the per-binding API snapshots are in CI (ADR 0027).
- A release candidate was published to every registry from one workflow run, with attestations, and installed from the registries by the published-package tests (ADR 0036).
- The CI time for a pull request stays under one hour; mutation and fuzz runs are scheduled, not per pull request.
- The in-repository benchmark gate is a required check and the binding-overhead results for the release candidate are published with the methodology (ADR 0035).

### Dependencies and support

- alef generates the bindings, so most binding work lands as alef template or configuration changes. alef is pinned to an exact version in `alef.toml`; a template change is merged in alef first, released, and adopted here with the regenerated output in one pull request.
- After 1.0.0 the latest 1.x minor receives fixes, the previous minor receives security fixes for six months, and 0.x is unsupported.

### Consequences

- Good, because every public claim at 1.0 has a failing-test counterpart.
- Good, because the tiering lets a binding ship honestly below Tier 1 instead of blocking the release or overstating itself.
- Good, because the phases put security and truthfulness before new features.
- Bad, because the service toolbox, which the roadmap presents as the next step, moves behind 1.0.
- Bad, because the README and package descriptions shrink before they grow.
- Bad, because five minor releases with breaking changes precede 1.0, and each needs a migration note.

### Confirmation

The `v1.0.0` GitHub milestone holds the epics that implement this record; the exit criteria above are the checklist of the release epic. `docs/roadmap.md` is rewritten to match the scope and phases in the Truth phase.

## Pros and Cons of the Options

### Narrow and true: freeze a small verified surface, tier the bindings, defer the rest

- Good, because it matches the capacity and the audit evidence.
- Bad, because it publicly retracts features the docs currently list.

### A 1.0 for the Rust crates plus Python and Node only

- Good, because it is the smallest scope that still includes bindings.
- Bad, because it leaves twelve published packages without any stated target, which the tiers of ADR 0026 provide at little extra cost.

### Feature-complete 1.0: implement every documented feature in all 14 bindings first

- Good, because nothing is retracted.
- Bad, because WebSocket, SSE, hooks, DI, gRPC and a test client would have to be built and verified in 14 bindings, three of which cannot start a server today.

### Rust-only 1.0: stabilise the Rust crates and leave every binding at 0.x

- Good, because the Rust crates are the best-tested part.
- Bad, because the bindings and code generation are the reason to choose Spikard over using axum directly.

## More Information

- Audit reports from December 2026 are summarised in the epics under the `v1.0.0` milestone.
- Superseded planning: the phasing in `docs/roadmap.md` (service toolbox first).
- Tracking epic: [#132](https://github.com/Goldziher/spikard/issues/132).
