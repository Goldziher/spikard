# Support matrix

This page shows what each language binding exports, which fixtures its test suite passes, and where to install it.
The docs build writes every table. {{ support.source }}

Spikard is experimental. The tiers describe the plan for 1.0.0 in
[ADR 0026](../adr/0026-tier-the-language-bindings-for-v1-0-0.md), and most bindings do not meet their tier yet.
[Promote a binding](../contributing/promote-a-binding.md) lists what each tier needs.

## Bindings

From 1.0.0, a Tier 1 package has the version of the workspace. A Tier 2 or Tier 3 package is a pre-release of that
version, unless its registry reads the version from the release tag: the last column then says so. All 0.x releases are
experimental, whatever the tier.

{{ support.bindings }}

"Oldest runtime" is the minimum that the package manifest sets. The Kotlin package sets a JVM version, and the Swift package
also a version of macOS and iOS. The Erlang/OTP version comes from the release data file. "Code generation" is what the CLI is planned to
guarantee for the language at 1.0.0 ([ADR 0032](../adr/0032-rebuild-code-generation-on-a-shared-ir-with-a-regeneration-contract.md)).
[Platform support](platform-support.md) lists the CPU, C library and language versions of every prebuilt package.

## Exported features

"yes" means that the binding exports every member the feature needs, and "2 of 3" that one is missing. An exported
member can still be broken. The test results below show whether it works.

### Tier 1 exports

{{ support.exports.1 }}

### Tier 2 exports

{{ support.exports.2 }}

### Tier 3 exports

{{ support.exports.3 }}

## Test results

Each row is a fixture category and links to its fixtures. The first row of a table names the kind of each suite and
links to it. A **real binding** suite starts the server of the binding and sends it requests. A **contract** suite sends
them to a mock server that is written in Rust, so its result does not show that the binding can serve a request
([ADR 0034](../adr/0034-count-only-suites-that-exercise-the-binding-as-e2e.md)). Only real binding suites count towards
a tier.

The C ABI has no generated suite, because Go and C# call the same exports. A category of the C ABI passes when the C
smoke test passed and the category passes in the Go suite and in the C# suite of the same run
([ADR 0043](../adr/0043-count-the-c-smoke-test-with-the-go-and-csharp-suites-for-the-c-abi.md)). Otherwise its cell names
what is missing. The smoke test does not run the fixtures, and the [mutation check](#mutation-check) does not cover it.

- **pass**: every test of the category passed. "pass (4 of 6)" means that the suite cannot run two of the fixtures.
- **3 failed**: three tests of the category failed.
- **not tested**: the suite can run none of the fixtures.
- **passes without the feature**: the tests also pass when the feature is removed from the test harness, so they prove
  nothing. See [Mutation check](#mutation-check).
- **no result**: the suite did not run, or did not run every fixture it should.
- **smoke test failed**: the C smoke test ran and did not pass.
- **no suite**: the binding has no generated suite.

### Tier 1 tests

{{ support.tests.1 }}

### Tier 2 tests

{{ support.tests.2 }}

### Tier 3 tests

{{ support.tests.3 }}

## Mutation check

A test that passes without the feature it is about proves nothing. A scheduled workflow removes the feature of each
fixture category from the test harness, for every suite that starts the server of its binding, and runs the category
again.

- **turned red**: a test that passed before now fails, so the category tests the feature.
- **still green**: every test that passed before still passes. Such a category does not count as passed.
- **not applicable**: the harness registers nothing for the category that could be removed.
- **error**: the check could not judge the category.

{{ support.mutation }}

## Tests that cannot pass yet

The tests of these fixtures run and fail. For some, the binding lacks what the fixture needs. For others, the binding has
it, but the generated test harness cannot set it: one application serves every fixture, so a fixture cannot have server
settings of its own. The last column says which. The tables of [exported features](#exported-features) show what a binding
has.

{{ support.gaps }}

## Skipped fixtures

These fixtures are not tested, for another reason than the ones above.

{{ support.skips }}
