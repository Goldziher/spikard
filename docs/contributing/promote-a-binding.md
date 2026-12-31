# Promote a binding

Each of the 14 language bindings has a tier, which sets what it is planned to promise from 1.0.0. A pull request moves a
binding up one tier when CI shows that the binding meets every criterion of the higher tier. The criteria come from
[ADR 0026](../adr/0026-tier-the-language-bindings-for-v1-0-0.md).

The [support matrix](../reference/support-matrix.md) shows the tier of each binding, what it exports and what its test
suite passes. Most bindings do not meet the criteria of their present tier yet, so work on those gaps is as useful as a
promotion.

## From Tier 3 to Tier 2

Copy this list into the pull request, and link the CI run or file for each item.

| | Criterion | What proves it |
| --- | --- | --- |
| ☐ | The binding exports the core feature set: routing, validation, server configuration, middleware configuration, authentication, errors, shutdown and a test client | `mise run docs:support:check` reports each member that is missing |
| ☐ | The generated e2e suite drives the server of the binding, and every fixture category of the core feature set passes | The leg of the language in `ci-bindings.yaml` runs the suite, and `mise run docs:support:check` checks each category. A suite listed under `contract_suites` in `crates/spikard-e2e-http/binding-gaps.json` does not count. The C ABI has no suite: the C smoke test and the Go and C# suites count for it ([ADR 0046](../adr/0046-count-the-c-smoke-test-with-the-go-and-csharp-suites-for-the-c-abi.md)) |
| ☐ | Package tests cover the public `App` API | `scripts/ci/python/package_tests.py` runs them in the leg of the language in `ci-bindings.yaml` (`package-tests: true`), and fails when no test ran |
| ☐ | The quickstart in the package README comes from an example that CI compiles | A program in `examples/<language>/`, named under `snippets` for the language in `alef.toml`. `mise run docs:sources:check` rejects typed code |
| ☐ | Prebuilt packages exist for the primary platforms | `platforms.toml` sets the platforms, and `mise run ci:workflows:check` compares them with the build jobs in `publish.yaml` |
| ☐ | An API change has a changelog entry | `CHANGELOG.md` |
| ☐ | The published version is a pre-release of the workspace version | `scripts/ci/release/tier_versions.py` stamps the version in the packaging job of `publish.yaml`, from 1.0.0 on. Its `check` runs in `mise run ci:workflows:check` and fails on a manifest without the marker. PHP, Swift and the C FFI have no marker, because their registries read the release tag |

Code generation for the language is a preview at Tier 2, and a benchmark app is optional.

## From Tier 2 to Tier 1

The binding meets the list above and this one.

| | Criterion | What proves it |
| --- | --- | --- |
| ☐ | The binding also exports lifecycle hooks, dependency injection, streams and Server-Sent Events, WebSocket and JSON-RPC | `mise run docs:support:check` |
| ☐ | The e2e suite passes every fixture category of that larger feature set, through the server of the binding | The same command |
| ☐ | Quickstart, guides and reference use code that CI compiles | Programs in `examples/<language>/`, included by the pages under `docs/`. `mise run docs:sources:check` rejects typed code |
| ☐ | Prebuilt packages exist for every required platform | `platforms.toml` and `mise run ci:workflows:check`. `test-published-packages.yaml` installs the published package |
| ☐ | `spikard generate` supports the language, and its output is tested | The tests in `crates/spikard-cli/tests/`, and `codegen` under `languages` in `platforms.toml` ([ADR 0032](../adr/0032-rebuild-code-generation-on-a-shared-ir-with-a-regeneration-contract.md)) |
| ☐ | A benchmark app exists | `tools/benchmark-harness/`. [#375](https://github.com/Goldziher/spikard/issues/375) tracks the benchmark suite |
| ☐ | The API follows semantic versioning from 1.0.0 | An API snapshot that CI compares. [#147](https://github.com/Goldziher/spikard/issues/147) tracks the snapshots |
| ☐ | The published version is the workspace version, not a pre-release | The same `check` of `scripts/ci/release/tier_versions.py`, which fails on a Tier 1 manifest with the marker |

## Change the tier

1. Run the e2e suite through `crates/spikard-e2e-http/scripts/suite_counts.py run LANGUAGE -- COMMAND` with the
   environment variable `E2E_REPORTS` set to a directory. The script keeps its report there. Then write
   `target/support-results.json` with `python3 scripts/ci/python/docs_support_matrix.py collect`, and run
   `mise run docs:support:check`. The **Support matrix** job of `ci-bindings.yaml` runs the same check in CI. The C
   ABI has no generated suite: before `collect`, run the C smoke test (`python3 scripts/check_ffi.py smoke`), the Go
   suite and the C# suite with the same `E2E_REPORTS` directory.
2. Set the new tier in `alef.toml`, the `tier` field under `[crates.readme.languages.<language>]`. It decides the
   published version, the platforms the release must build, the notice in the package README, the tables of this
   site and the tier that the CLI and its MCP server report.
3. Run `python3 crates/spikard-cli/scripts/generate_coordinates.py` and commit
   `crates/spikard-cli/src/coordinates/table.rs`, which holds the tiers for the CLI.
4. Run `mise run ci:workflows:check`. It names each platform that `publish.yaml` does not build yet, and
   `docs/reference/platform-support.md` when that page must be rendered again. It fails when `table.rs` is stale.
5. Run `mise run readme:generate` and commit the files it writes.
6. Open the pull request with the list above. `mise run docs:support:check` now compares the binding with its new tier.

## Open work for the Tier 3 bindings

The [`help wanted`](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22) label
marks issues that are open to anyone.

| Binding | Start here |
| --- | --- |
| Swift | [Make the package work as a SwiftPM dependency (#270)](https://github.com/Goldziher/spikard/issues/270) |
| Dart | [Return typed values and ship an example that compiles (#271)](https://github.com/Goldziher/spikard/issues/271) |
| Zig | [Make the `App` compile and export it (#272)](https://github.com/Goldziher/spikard/issues/272) |
| Kotlin-Android | [Fix the Gradle layout and add the package to CI (#273)](https://github.com/Goldziher/spikard/issues/273) |
| WebAssembly | No `help wanted` issue. [#269](https://github.com/Goldziher/spikard/issues/269) tracks the unit tests |

WebAssembly and Kotlin-Android are planned as packages for codecs, validation and configuration. They have no server, so
they cannot meet the core feature set.
