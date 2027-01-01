# Contributing

Thanks for helping shape Spikard! The fastest way to get started is to follow the mise tasks (`mise tasks ls`) and language-specific READMEs.

## Where to start

Spikard is experimental and pre-1.0, so contributions land quickly and genuinely shape the design.

- **[Good first issues](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)** — scoped to be finishable in an evening, mostly self-contained documentation snippets for a single binding.
- **[Help wanted](https://github.com/Goldziher/spikard/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22)** — larger pieces of work, including the post-1.0 subsystems on the [roadmap](roadmap.md). Each is backed by an ADR.
- **[Promote a binding](contributing/promote-a-binding.md)** — what a binding needs for the next tier, the CI job that proves each point, and open work for each Tier 3 binding.
- **Found something wrong?** Opening an issue is a contribution. Rough edges, confusing errors, and docs that do not match reality are all worth reporting.

Before opening a PR, run `mise run check` (formatting, linting, and docs consistency).

## Setup

```bash
mise run setup
```

This installs the pinned tools, the dependencies of the Rust core and of every binding, and the Git hooks. It needs the
`alef` command and the toolchain of each binding.

## Common Tasks

- `mise run build` – build the Rust core; `mise run build:all` also builds the bindings
- `mise run test` – test the Rust core; `mise run test:all` also tests the bindings
- `mise run lint` / `mise run format` – apply linters and formatters
- `mise run docs:serve` – work on this documentation locally
- `mise run docs:build` – check the sources of the documentation and build the site

## Documentation sources

The docs build fails on code and values that somebody typed into a page.

- **Code blocks** are regions of the programs in `examples/`. The region `app` in `examples/python/hello-world/`
  becomes `docs/snippets/python/hello-world/app.md`, which a page or a README template includes. Shell, configuration and output
  blocks need no region, and neither does a dependency line whose fence has the title of a manifest in its language, such as
  an `elixir` fence with `title="mix.exs"`. Braces in a region are code, so no variable is replaced there.
- **Values** are variables in double braces: `version`, `version_minor`, and `package`, `minimum`, `runtimes` or `tier`
  followed by a dot and a name. They come from `Cargo.toml`, `platforms.toml` and the package manifests.
  `scripts/ci/python/docs_facts.py` lists them.
- **The [support matrix](reference/support-matrix.md)** has no typed cells. `scripts/ci/python/docs_support_matrix.py` writes its
  tables from the reference pages, the fixtures, the e2e results of CI and `platforms.toml`. A new fixture category needs
  an entry in `scripts/ci/python/docs_support_matrix.toml`.
- **`README.md`** comes from `templates/readme/root.md`.
- **`llms.txt` and `llms-full.txt`** are build output; no file under `docs/` holds them. `scripts/ci/python/docs_llms.py`
  writes one line for each page of the navigation in `zensical.toml`, with the first paragraph of the page. The full text
  has the guides and the `app` region of `examples/<language>/hello-world/` for each Tier 1 language, and leaves
  out a code block that no example backs.
- **Package READMEs** come from `templates/readme/`. Once a language has that `app` region, its block in `alef.toml` must
  set `snippets.quickstart` to `hello-world/app.md`; then run `mise run readme:generate`.

A comment line opens a region and another closes it, in the comment syntax of the file:

```text
# region: app
...
# endregion
```

After you change an example, a manifest or a template, run `mise run docs:render` and commit the files it writes.
`mise run docs:sources:check` runs the checks without building the site. The hand-written blocks that still wait for an
example are listed in `scripts/ci/python/docs_unsourced_blocks.txt`. The build fails when the list holds more entries than
`UNSOURCED_LIMIT` in `docs_build.py`. Lower the limit when you remove an entry, and do not raise it.

## Guidelines

- Keep behavior consistent across bindings; add fixture-driven tests when adding new features.
- When you add or delete a fixture, change the number of its category under `[fixtures]` in `fixtures/skips.toml`.
  Every e2e suite fails when it collects or skips a different number of tests than that file expects. A test that a
  suite leaves out, skips or runs without a check needs an entry there with a reason.
  `python3 crates/spikard-e2e-http/scripts/suite_counts.py verify` checks the file against the fixtures.
- Prefer contract-first changes: update schemas, generators, and ADRs where relevant.
- Run `cargo fmt`, `cargo clippy`, `ruff`, `biome`, and language-specific tools before opening a PR.

For more detail, see the root `CONTRIBUTING.md` file and ADRs that cover design intent.
