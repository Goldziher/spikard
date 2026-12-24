---
status: accepted
date: 2025-11-20
decision-makers: ["Project maintainers"]
---

# Architecture and Principles

## Context and Problem Statement

Spikard is a Rust-first web toolkit that ships comparable APIs across Python, Node/Bun, Ruby, and PHP. We need a durable statement of principles and a concise architecture map that matches the current codebase and bindings.

## Considered Options

- Architecture and Principles

## Decision Outcome

Chosen option: "Architecture and Principles", because it is the only option this record documented; it was written before the log adopted MADR and names no alternatives.

- **Rust core owns correctness and performance**: HTTP parsing, routing, validation, middleware, streaming, SSE, and WebSockets live in `crates/spikard-http` with shared types in `crates/spikard-core`.
- **Bindings surface idiomatic APIs**: PyO3 (`crates/spikard-py`), napi-rs (`crates/spikard-node`), Magnus (`packages/ruby/ext/spikard_rb/native`), and ext-php-rs (`crates/spikard-php`) expose the same behaviors with language-specific ergonomics (decorators/blocks/functions).
- **Spec- and fixture-driven**: `testing_data/` is the canonical contract; fixtures, schemas, and generators drive the HTTP runtime, bindings, and e2e suites.
- **Code generation is first-class**: `crates/spikard-cli` and `crates/spikard-codegen` generate routes/tests and handlers from OpenAPI, AsyncAPI, OpenRPC, and Protobuf schemas.
- **Simplicity over reinvention**: prefer standards (IETF drafts, RFC 9457), reuse existing crates (hyper/axum/tower/jsonschema), and keep feature parity instead of per-language divergence.

### Consequences

- Performance-sensitive paths stay centralized in Rust; bindings should avoid reimplementing parsing or validation.
- API additions must be reflected across bindings and routed through shared configs/types.
- New features should arrive with fixtures in `testing_data/`, codegen coverage, and e2e tests for every supported language.
- ADRs and docs must be kept in lockstep with the Rust runtime and bindings.

## More Information

- Runtime: `crates/spikard-http`, `crates/spikard-core`
- Bindings: `crates/spikard-py`, `crates/spikard-node`, `packages/ruby/ext/spikard_rb/native`, `crates/spikard-php`
- Fixtures: `testing_data/`
- Codegen/CLI: `crates/spikard-cli`, `crates/spikard-codegen`
