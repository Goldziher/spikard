---
status: proposed
date: 2026-12-31
decision-makers: ["Project maintainers"]
amends: ["0034"]
---

# Count the C smoke test with the Go and C# suites for the C ABI

## Context and Problem Statement

ADR 0026 makes the C ABI a Tier 2 binding, and ADR 0034 counts only real-binding suites towards a tier. The C ABI has no generated suite, so its column of the support matrix says "no suite" and the tier check reports every category of it. It has a C smoke test, which starts a server through the exports but does not run the fixtures. The Go and C# packages call the same exports, and each has a real-binding suite that does. What must the C ABI show to meet its tier?

## Decision Drivers

- A green cell must come from a test run, and disappear when the result is missing.
- A second harness for the same exports costs a suite to write and to run on every pull request.
- The page must not suggest that fixtures ran from C.

## Considered Options

- A rule that accepts the C smoke test together with the Go and C# suites
- A C harness that runs the core fixture categories

## Decision Outcome

Chosen option: "A rule that accepts the C smoke test together with the Go and C# suites", because the fixtures already reach the exports through two languages, and the smoke test shows what they cannot: that the header compiles as C and that a C program can serve a request.

- A category of the C ABI is green when the C smoke test passed, and the category is green in the Go suite and in the C# suite, all in the same run. A missing result, a failed smoke test or a red category in either suite makes the check fail.
- The cell shows the smaller number of tested fixtures of the two suites.
- The names of the suites are data: `smoke` and `suites` of `bindings.ffi` in `scripts/ci/python/docs_support_matrix.toml`.
- The rule is for the C ABI only. It does not let another binding borrow a suite.

### Consequences

- Good, because the column shows results without a second harness.
- Bad, because a gap of the Go or C# package, or of their harnesses, turns the cell of the C ABI red although the exports may serve the fixture.
- Bad, because an export that neither package calls is tested only as far as the smoke test reaches.
- Neutral, because the mutation check does not run for the C ABI. It runs for the two suites that the cell depends on.

### Confirmation

`scripts/tests/test_docs_support_matrix.py` removes the smoke result and each of the two suite results, and requires the tier check to fail.

## Pros and Cons of the Options

### A rule that accepts the C smoke test together with the Go and C# suites

- Good, because it adds no harness to keep in step with the fixtures.
- Bad, because the evidence for the fixtures is indirect.

### A C harness that runs the core fixture categories

- Good, because the evidence is direct.
- Bad, because a C program that registers every route, reads the request envelope and writes the response envelope is a binding of its own, to be maintained for an audience that writes a binding instead.

## More Information

- ADR 0026 sets the tiers, and ADR 0034 the suites that count.
- [#453](https://github.com/Goldziher/spikard/issues/453).
