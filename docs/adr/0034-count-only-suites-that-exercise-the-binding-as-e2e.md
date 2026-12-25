---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Count only suites that exercise the binding as e2e

## Context and Problem Statement

ADR 0003 makes fixtures the contract and ADR 0024 records that the WASM suite is contract testing because it drives a Rust mock server. The audit found the same weakness everywhere. Six of the fourteen e2e legs (PHP, C#, Kotlin, Dart, Zig, WASM) send every request to the Rust mock server and never call the binding. In the other eight, the generated harness registers a handler that returns the fixture's expected response, so a test for hook ordering passes with no hook registered and a gRPC test passes by posting JSON. Some harnesses implement CORS preflight in the host language. Package-level tests are scaffold seeds or absent, the ergonomic `App` wrappers are untested, and `testing_data/` is read by no binding suite while a second fixture tree in `fixtures/` drives generation. What must a suite do to count as evidence that a binding works?

## Decision Drivers

- A test must fail when the feature it names is removed from the binding.
- The expected response must be produced by the system under test, not supplied to it.
- One fixture corpus, so the Rust suite and the binding suites test the same contract.

## Considered Options

- Behaviour fixtures with real handlers, a mutation check, and separate labelling of contract suites
- Keep echo harnesses and add hand-written tests per binding
- Test only the Rust core and trust generation

## Decision Outcome

Chosen option: "Behaviour fixtures with real handlers, a mutation check, and separate labelling of contract suites", because it is the only option whose green result depends on the binding.

- **Two suite kinds.** A real-binding suite starts the binding's own server through its public ergonomic `App` and drives it over the network. A contract suite drives the Rust mock server and tests only the client side of a binding. Each generated suite is labelled with its kind in its name, its CI job and the support matrix. Only real-binding suites count toward a tier (ADR 0026). ADR 0024 becomes the general rule rather than a WASM exception.
- **Behaviour fixtures.** A fixture describes the request, the route's configuration and a handler behaviour drawn from a small closed vocabulary: echo the validated input, return a fixed value, raise a named error, sleep, emit a stream, record a hook call, read an injected dependency. The harness implements each behaviour once per language. The expected response is asserted by the test and never passed to the handler.
- **Feature fixtures exercise features.** A hooks fixture registers hooks through the binding and asserts the recorded order. An auth fixture configures auth through the binding's `ServerConfig`. No harness implements protocol behaviour in the host language.
- **Mutation check.** For each fixture category, CI runs the suite once against a harness with that feature's registration removed and requires it to fail. A category whose suite still passes is reported as testing nothing.
- **Counts.** Each suite asserts the number of tests collected against the number of fixtures in its feature set; a skip list is explicit, per binding, and reviewed.
- **One corpus.** `fixtures/` and `testing_data/` merge into one tree with one schema; the Rust integration tests and the generators read the same files.
- **Package tests.** Each Tier 1 and Tier 2 package has unit tests for its ergonomic layer, and `crates/spikard-ffi` has a C smoke test.
- **Cost.** Real-binding suites run per pull request for the bindings a change touches; the mutation check, fuzzing and sanitizer runs are scheduled. A pull request's CI stays under one hour.
- **Deeper checks on the core.** Property tests for routing and validation, fuzz targets for the parsers and the C ABI entry points, and Miri or sanitizer runs for the FFI and JNI crates run on a schedule.
- **Published packages.** The published-package tests install from each registry and run the real-binding suite for that binding; one missing package fails its own job only.

### Consequences

- Good, because the parity matrix can be generated from results that mean something.
- Good, because missing features in a binding become red tests instead of silent passes.
- Bad, because most suites will fail when first converted; that is the Truth phase of ADR 0025 doing its job.
- Bad, because the e2e generator and its fixture schema need a breaking revision in alef and `spikard-e2e-http`.

### Confirmation

The mutation check job is itself the confirmation: it lists, per binding and category, whether removing the feature turned the suite red. The count assertion is verified once by deleting a fixture and observing the failure.

## Pros and Cons of the Options

### Behaviour fixtures with real handlers, a mutation check, and separate labelling of contract suites

- Good, because a pass is evidence.
- Bad, because it requires generator work before any binding work can be verified.

### Keep echo harnesses and add hand-written tests per binding

- Good, because no generator change.
- Bad, because fourteen hand-written suites are what the project moved away from, and the generated suites would keep reporting false parity.

### Test only the Rust core and trust generation

- Good, because it is cheap.
- Bad, because generated binding code is where the audit found most defects.

## More Information

- ADR 0003, ADR 0024 (generalised), ADR 0022 (service testing, deferred), ADR 0026.
- Tracking epic: [#212](https://github.com/Goldziher/spikard/issues/212).
