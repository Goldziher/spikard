---
status: proposed
date: 2027-01-01
decision-makers: ["Project maintainers"]
amends: ["0001", "0003", "0012"]
---

# Keep one fixture tree under fixtures and spec inputs under specs

## Context and Problem Statement

ADR 0001, 0003 and 0012 name `testing_data/` as the canonical corpus. alef read `fixtures/` only, and a few Rust tests
read `testing_data/`, so a case could differ between the two trees or run in neither. Where do test cases and spec
documents live?

## Considered Options

- One fixture tree, `fixtures/`, with spec documents under `specs/`
- `testing_data/` as the one tree, and alef reads it
- Two trees with a script that reports drift

## Decision Outcome

Chosen option: "One fixture tree, `fixtures/`, with spec documents under `specs/`", because alef and the e2e harness
already read `fixtures/` and its schema.

- `fixtures/<category>.json` holds the cases that the generated suites run and that the Rust tests read.
- `fixtures/pending/_<category>.json` holds the cases that no generated suite runs, each with the reason in `pending`.
- `fixtures/schema.json` is the one schema. It replaces the per-category schemas that ADR 0003 names.
- `specs/` holds the inputs that are not cases: OpenAPI, AsyncAPI, OpenRPC, Protobuf and SQL documents and the benchmark
  workloads.
- `mise run fixtures:validate` replaces `testing_data/scripts/validate.py`.

### Consequences

- Good, because a case exists once, and a change of it reaches every test that reads it.
- Bad, because the cases under `fixtures/pending/` are validated but not run.

### Confirmation

`mise run fixtures:validate` checks every file against the schema, fails if `testing_data/` exists, and prints the number
of cases. CI runs it in the policy job of `ci-validate.yaml`.
