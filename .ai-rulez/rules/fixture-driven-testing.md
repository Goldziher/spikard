---
type: Decision
title: Fixture Driven Testing
x-ai-rulez:
  kind: rule
  id: fixture-driven-testing
  metadata:
    priority: critical
---

# Fixture-Driven Testing

Every behaviour change needs a fixture. `fixtures/` is the only fixture tree, in the format of `fixtures/schema.json`:

- `fixtures/<category>.json`: alef generates the suites under `e2e/<lang>/` from these files, and the Rust crates' tests read them.
- `fixtures/pending/_<category>.json`: cases that no generated suite runs, each with the reason in `pending`. alef skips a name that starts with `_`.

`specs/` holds the inputs that are not cases: OpenAPI, AsyncAPI, OpenRPC, Protobuf and SQL documents and the benchmark workloads. `mise run fixtures:validate` checks the tree and prints the number of cases.

## Workflow

1. Add or update the fixture, then run `mise run fixtures:validate` and `mise run e2e:lint`.
2. Run `mise run e2e:generate`. Never edit `e2e/<lang>/` by hand.
3. Run `mise run test` for the Rust core.
4. Run `mise run e2e:build`, then one suite, for example `mise run python:e2e`, or all of them with `mise run e2e:test`. `mise run e2e:all` generates, builds and tests.
5. Run `mise run test:bindings` for the package tests, for example `packages/python/tests/`, `packages/ruby/spec/` and `packages/dart/test/`.

## What a green suite proves

Most generated suites replay the fixture's expected response or talk to the Rust mock server, so a pass is not evidence that a binding works. ADR 0034 counts only suites that drive the binding's own server. Do not cite another suite as proof of a binding feature.

## Never

- Ship a core change without running `mise run test`.
- Add behaviour without a fixture.
- Test language-specific behaviour in Rust tests; use the binding's package tests.
- Add task aliases for e2e workflows.
