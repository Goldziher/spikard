# Contributing to Spikard

Thanks for your interest in contributing to Spikard. This guide covers how to set up your environment, which files to edit, and how to test and submit a change.

For full documentation, visit [the documentation site](https://goldziher.github.io/spikard/).

## Where to start

Spikard is experimental and pre-1.0, which means contributions land quickly and genuinely shape the design.

- **[Good first issues](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)** are scoped to be finishable in an evening.
- **[Help wanted](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22)** lists larger work, each item backed by an ADR that describes the intended design. Comment on the issue before you start so effort is not duplicated.
- **[Promote a binding](docs/contributing/promote-a-binding.md)** lists the criteria that move a language binding to a higher tier, the CI job or file that proves each one, and the open work per Tier 3 binding.
- **Found something wrong?** Opening an issue is a contribution. Rough edges in the API, confusing errors, and docs that do not match reality are all worth reporting.

## Documentation-only changes

You need no language toolchain for these.

1. Edit the Markdown under `docs/`, except `docs/reference/`, which is partly generated: check the file header first. To change the root `README.md`, edit `templates/readme/root.md`, run `python3 scripts/ci/python/docs_build.py render` and commit both files.
2. Preview the site if you want to. This needs only [uv](https://docs.astral.sh/uv/):

   ```bash
   uv run --frozen --only-group docs python scripts/ci/python/docs_build.py serve
   ```

3. Open a pull request with a `docs: ...` title. CI lints the prose.

Run every example you add. If you cannot run it, say so in the pull request.

## Prerequisites

[mise](https://mise.jdx.dev/) installs the tools pinned in `mise.toml`: Python, uv, Node.js, pnpm, Go, Java, Maven, Gradle, Ruby, Zig, poly and the linters. Rust comes from [rustup](https://rustup.rs/) and `rust-toolchain.toml`.

Those are enough to build the Rust core and test its crates. The full `mise run test` needs more, because the `spikard-cli` tests check generated code with the tools of each target language:

- PHP with Composer: run `composer install --ignore-platform-req=ext-spikard_php` in `packages/php`, which installs Mago
- Elixir
- the Ruby gems of `packages/ruby`: run `bundle install` there
- the pnpm workspace: run `pnpm install` in the repository root

To build a binding you also need its toolchain. These are the minimum supported versions:

| Binding | Requirement | Installed by mise |
| --- | --- | --- |
| Rust core | Rust 1.99, edition 2024 | No, by rustup |
| Python | Python 3.11 | Yes |
| TypeScript/Node, WebAssembly | Node.js 22 and pnpm | Yes |
| Ruby | Ruby 3.3 | Yes |
| PHP | PHP 8.3 and Composer | No |
| Elixir | Elixir 1.17 | No |
| Go | Go 1.27 | Yes |
| Java | JDK 25 and Maven | Yes |
| Kotlin | JDK and Gradle; the Android SDK for the Android package | Yes, except the Android SDK |
| C# | .NET 10 | No |
| Dart | Dart 3.13 | No |
| Swift | Swift 6.2 | No |
| Zig | Zig 0.17 | Yes |

`mise run setup` and the tasks that build or test bindings call the [alef](https://github.com/xberg-io/alef) command. Install the version that `alef_version` in `alef.toml` names:

```bash
cargo install alef --version "$(sed -n 's/^alef_version = "\(.*\)"/\1/p' alef.toml)" --locked
```

## Setup

```bash
git clone https://github.com/Goldziher/spikard.git
cd spikard
mise install
```

That is enough to build the Rust core and test its crates. To install the dependencies of every binding as well, run:

```bash
mise run setup
```

Install the git hooks with `poly hooks install`.

## Development workflow

`mise tasks ls` lists every task.

### Building

```bash
mise run build              # Rust core, debug
mise run alef:build         # Language bindings
mise run build:all          # Both
mise run rust:build:release # Rust core, release
mise run rust:cli:build     # The spikard binary
```

### Testing

```bash
mise run test               # Rust workspace, including the spikard-cli code generation tests
mise run rust:test:quick    # Rust unit tests only
mise run test:bindings      # Package tests of the bindings
mise run test:all           # Rust core and bindings
```

`mise run test` runs the tests with [cargo-nextest](https://nexte.st) and fails when a test that cargo lists did not run. `mise run setup` installs nextest; `mise run rust:nextest:install` installs only that.

The first two need the PHP, Elixir, Ruby and Node.js tools listed under [Prerequisites](#prerequisites). To test the core crates with only Rust installed, run:

```bash
cargo test --locked -p spikard -p spikard-core -p spikard-http -p spikard-graphql -p spikard-codegen
```

CI runs the full suite on every pull request that changes a crate. It also measures the line coverage of the core Rust crates and compares it with the base commit; `mise run rust:coverage` writes the same report. `mise run bindings:test <language>` runs the package tests of one binding.

The end-to-end suites under `e2e/<lang>/` are generated from `fixtures/`:

```bash
mise run e2e:generate       # Regenerate the suites
mise run e2e:build          # Build the bindings they use
mise run python:e2e         # Run one suite; also node:e2e, ruby:e2e and so on
mise run e2e:test           # Run all of them
```

The `Mutation check` workflow runs each fixture category against a harness without the feature of that category, and fails
if the category stays green ([ADR 0034](docs/adr/0034-count-only-suites-that-exercise-the-binding-as-e2e.md)). It runs weekly
and on release-candidate tags. To check one binding locally, with its toolchain installed:

```bash
python3 scripts/ci/python/mutation_check.py run ruby --output mutation/ruby.json
```

To prove that the check can fail, add `--replay body_limits`, or set the `replay` input of the workflow. The handlers of
that category then answer with the expected response, and the run must fail.

### Linting and formatting

```bash
mise run lint               # All linters
mise run format             # Apply formatting
mise run check              # Format check, lint, versions, ADR log, workflows and task names
```

[poly](https://github.com/polylint/polylint) runs the linters. To check only the files you changed, run `poly lint <paths>` and `poly fmt <paths>`; add `--fix` to write the changes.

| Language | Checks |
| --- | --- |
| Rust | `cargo fmt`, `clippy -D warnings`, `cargo deny` |
| Python | `ruff`, `pyrefly check` |
| TypeScript | poly |
| Ruby | `rubocop`, `steep` (`mise run ruby:lint`) |
| PHP | `mago`, through poly |
| Elixir | `credo --strict`, `dialyzer` (`mise run elixir:typecheck`) |
| Go | `golangci-lint` (`mise run go:lint`) |
| C#, Dart, Swift, Kotlin/Android | `mise run csharp:lint`, `mise run dart:lint`, `mise run swift:lint`, `mise run kotlin-android:lint` |

### Public Rust API

[ADR 0027](docs/adr/0027-freeze-the-public-api-surface-under-a-stability-policy.md) sets the rules for the public API of `spikard`, `spikard-core` and `spikard-http`. The API of each crate is recorded in `crates/<crate>/tests/public-api/`: `default.txt` for the default features, `all.txt` for all features. CI fails when the code and these files differ.

If you change a public item, update the snapshots and commit them with your change:

```bash
mise run rust:api:install   # Once: installs the pinned cargo-public-api
mise run rust:api:snapshot  # Update the snapshots
mise run rust:api:check     # What CI runs
```

Read the diff: it is the API change you are asking for. CI compares the snapshots on Linux, so take them on Linux if another platform gives a different result.

Public signatures may name types only from the standard library, `http`, `bytes`, `serde`, `serde_json`, `tower` and the Spikard crates. `foreign-paths.baseline` lists the violations that existed when the rule was added. It can only shrink: `rust:api:snapshot` removes the entries you fix and fails on a new one, so wrap the foreign type instead of adding a line. Every public struct and enum is `#[non_exhaustive]`, with a builder or `Default` where callers build it. `exhaustive.baseline` lists the types that do not have the attribute yet. It shrinks in the same way, so add the attribute to a new type instead of adding a line. A Cargo feature may only add items: the check fails when all features remove or change an item of the default features. Errors as `String`, `#[doc(hidden)]` outside a `__private` module and items from a Spikard crate without a snapshot are reported, but do not fail yet. The last group includes the `spikard-graphql` types that `spikard` re-exports: CI does not see a change to their fields or signatures, so check it by hand.

`mise run rust:semver` compares the three crates with their last published release. The comparison is not with the base branch: while `main` has breaking changes that are not released yet, every pull request that triggers the job fails without the `breaking-change` label, even if it breaks nothing itself. Before 1.0.0, add the label and rerun the failed job. From 1.0.0 on, the label has no effect: a breaking change needs a new major version.

### Snapshots of generated code

The output of the OpenAPI and AsyncAPI generators for Rust, Python, TypeScript and Ruby is compared with the files in `crates/spikard-codegen/tests/fixtures/`. `crates/spikard-cli/tests/fixtures/generated_files.txt` holds a hash of every file that the CLI writes, for all languages. The Protobuf output, the JSON schemas in `docs/cli/schemas/`, the MCP tools and the generated parts of `docs/mcp.md` are compared in the same way. If you change a template, a generator or an operation, update them and commit them with your change:

```bash
mise run codegen:snapshots
```

The tests need Python, Ruby, Node.js, PHP and Elixir. If you do not have them, take the artifact `codegen-snapshots` of the failed job "Rust test (ubuntu-latest)": delete the directories that it holds, then unpack it into the root of the repository.

Read the diff: it is the change that users see in their generated code.

### Minimum supported Rust version

The published crates build on Rust 1.99, the `rust-version` in the root `Cargo.toml`. `rust-toolchain.toml` pins a newer toolchain for development, so your build can pass with an API that 1.99 does not have. CI runs `mise run rust:check:msrv` on every pull request that changes a crate. To run it yourself, install the toolchain with `rustup toolchain install 1.99 --profile minimal`.

From 1.0.0 the minimum rises only in a minor release, and never to a toolchain less than six months old. [ADR 0027](docs/adr/0027-freeze-the-public-api-surface-under-a-stability-policy.md) sets this policy and the version for 1.0.0.

## Generated and hand-written files

Most of the files in this repository are generated. An edit to one is lost at the next regeneration, so find the source first. The file header says "generated by alef — DO NOT EDIT"; `.alef-ownership.toml` lists the generated files that cannot carry a header.

| Do not edit | Edit instead | Regenerate with |
| --- | --- | --- |
| Binding crates such as `crates/spikard-py`, `crates/spikard-node`, `crates/spikard-php`, `crates/spikard-wasm`, `crates/spikard-ffi`, `crates/spikard-jni` | The Rust API in `crates/spikard*`, `alef.toml`, or the emitters in `crates/spikard-alef-ext` | `mise run alef:generate` |
| Generated sources in `packages/<lang>/` | The same | `mise run alef:generate` |
| `e2e/<lang>/` | `fixtures/`, or the emitters in `crates/spikard-e2e-http` | `mise run e2e:generate` |
| `docs/reference/api-*.md` | Rust doc comments and `alef.toml` | `mise run alef:docs`, or `mise run alef:generate` after a change of `alef.toml` |
| The App section of `docs/reference/api-*.md` | The `App` of each package and `examples/` | `mise run alef:generate`, `mise run docs:render`, `mise run docs:reference:render`, then `mise run alef:generate` again |
| The ADR entries in `zensical.toml` | `docs/adr/` | `mise run docs:reference:render` |
| Package READMEs and the root `README.md` | `templates/readme/` and `alef.toml` | `mise run readme:generate` |
| Versions in package manifests | `Cargo.toml`, through `mise run version:set <version>` | `mise run version:sync` |
| `skills/`, and `plugin/` except its `README.md` | `plugin/.ai-rulez/` | `mise run plugin:generate` |
| `AGENTS.md`, `CLAUDE.md` (not committed) | `.ai-rulez/` | `npx -y ai-rulez@latest generate` |

`mise run alef:generate` runs `alef all --clean`, which also formats the output, then `mise run alef:replace`, which applies the text replacements of `alef.toml` and formats the Elixir suites again (it needs `mix`), and then builds the Dart bridge crate. It warns about a formatter that is not installed and skips it; after you install that formatter, run `mise run alef:format`. Commit the source and the regenerated output together. `mise run alef:verify` tells you whether the output is current.

If the fix belongs in alef's own templates, change it in [alef](https://github.com/xberg-io/alef) first. Spikard adopts it with the next `alef_version`.

Hand-written: the core crates (`spikard`, `spikard-core`, `spikard-http`, `spikard-graphql`, `spikard-codegen`, `spikard-cli`), the alef extension crates, `fixtures/`, `testing_data/`, `docs/` outside the generated reference, and tests such as `packages/python/tests/test_app.py`.

## Architecture

All business logic lives in the Rust core. Bindings convert types and errors, and integrate with the host runtime. Never duplicate logic across bindings.

The 14 bindings do not carry the same guarantee. [ADR 0026](docs/adr/0026-tier-the-language-bindings-for-v1-0-0.md) sets three tiers for 1.0.0: Python, TypeScript/Node and Ruby first; PHP, Elixir, Go, Java, Kotlin, C# and the C FFI as previews; Swift, Dart, Zig, WebAssembly and Kotlin-Android as experimental.

See the [Architecture Decision Records](docs/adr/) for the design rationale. ADR 0025 to 0039 are the accepted design of 1.0.0, not a description of current behaviour.

## Adding a feature

1. Implement it in the Rust core, with tests.
2. Add a fixture under `fixtures/`, and under `testing_data/` when a Rust test reads it.
3. Expose it to the bindings through the public API of `crates/spikard` and `alef.toml`, then regenerate.
4. Update the documentation.

## Promoting a binding

A pull request moves a binding up a tier when CI shows that it meets every criterion of the higher tier. [Promote a binding](docs/contributing/promote-a-binding.md) lists each criterion with the CI job or file that proves it, and open work for each Tier 3 binding. Issues with the [`help wanted`](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22) label are open to anyone.

## Submitting a pull request

1. Fork the repository and create a feature branch from `main`.
2. Make your changes. Keep one pull request to one topic.
3. Run `mise run check` and `mise run test`. Both must pass. If you change only a core crate and lack the extra tools, run the [Rust-only command](#testing) instead and let CI run the rest. A change to `spikard-cli` needs the full suite.
4. Add an entry under `[Unreleased]` in `CHANGELOG.md` if users will notice the change.
5. Submit the pull request with a [conventional commit](https://www.conventionalcommits.org/) title, for example `fix(python): return 422 for an invalid query parameter`.

## Reporting issues

Open an issue at [github.com/Goldziher/spikard/issues](https://github.com/Goldziher/spikard/issues). Report a security problem as [SECURITY.md](SECURITY.md) describes, not in a public issue.

## License

By contributing, you agree that your contributions will be licensed under the MIT License.
