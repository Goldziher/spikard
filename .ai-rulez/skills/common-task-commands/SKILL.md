---
type: Playbook
title: Common Task Commands
description: Common Task Commands
x-ai-rulez:
  kind: skill
  id: common-task-commands
  metadata:
    priority: critical
---

# Common Task Commands

`mise tasks ls` is the source of truth. If a task is not listed there, it does not exist.

**Setup**:

- `mise run setup`: install the toolchains, the binding dependencies and the governance hooks. It calls the `alef` CLI, which mise does not install.
- `poly hooks install`: install poly's git hook shims.

**Build**:

- `mise run build`: Rust core, debug.
- `mise run alef:build`: language bindings.
- `mise run build:all`: core plus bindings.
- `mise run rust:build`: Rust crates with the `BUILD_PROFILE` profile (`dev`, `release` or `ci`; default `release`).
- `mise run rust:build:dev`, `mise run rust:build:release`: one fixed profile.
- `mise run rust:cli:build`: the `spikard` binary.
- `mise run rust:ffi:build`: the C ABI library.

**Test**:

- `mise run test`: Rust workspace tests. The `spikard-cli` tests check generated code, so they need PHP with Composer and the dependencies of `packages/php` (Mago), Elixir, the `packages/ruby` bundle and the pnpm workspace.
- `cargo test --locked -p spikard -p spikard-core -p spikard-http -p spikard-graphql -p spikard-codegen`: core tests that need only Rust.
- `mise run rust:test:quick`: Rust unit tests only; needs the same toolchains.
- `mise run test:bindings`: package tests of every binding.
- `mise run test:all`: both.
- `mise run dart:test`, `mise run swift:test`, `mise run kotlin-android:test`: single package suites.
- `mise run test-apps:all`: the apps that install the published packages.

**E2E**:

- `mise run e2e:lint`: validate the fixtures.
- `mise run e2e:generate`: regenerate the suites from `fixtures/`.
- `mise run e2e:build`: build the bindings the suites need.
- `mise run e2e:test`: run every suite. One language: `mise run python:e2e`, `mise run node:e2e`, `mise run ruby:e2e`, and so on.
- `mise run e2e:all`: generate, build and test.

**Lint and format**:

- `mise run lint`: every linter through poly.
- `mise run format`: format in place; excludes alef output.
- `mise run format:check`: check formatting.
- `mise run rust:lint:check`: `cargo fmt --check` and clippy.
- `mise run check`: format check, lint, manifest versions, ADR log, workflow policy and the task names in the docs.

**Docs**:

- `mise run docs:serve`, `mise run docs:build`: the documentation site.
- `mise run docs:check`: manifest versions against `Cargo.toml`.
- `mise run docs:lint:links`: links.
- `mise run readme:generate`: package READMEs and the root README.

**Generated output**:

- `mise run alef:generate`: `alef all --clean`, which also formats, then `mise run alef:replace`, which applies the `text_replacements` of `alef.toml` and formats the Elixir suites again (it needs `mix`), then a build of the Dart bridge crate. It warns about a formatter that is not installed and skips it.
- `mise run alef:format`: format alef output, for example after installing a missing formatter.
- `mise run alef:verify`: check that alef output is current.
- `mise run plugin:generate`: agent plugin and public skills from `plugin/.ai-rulez/`. The rule `agent-plugin` covers the source.
- `mise run ai:check`: validate both ai-rulez configurations and their output.

**Versions**:

- `mise run version:show`, `mise run version:set X.Y.Z`: print or set the version. After setting it, run `mise run plugin:generate`.
- `mise run version:sync`: sync manifests from `Cargo.toml` and regenerate alef output.
- `mise run clean`: remove build artifacts.

Do not add aliases for build, alef or e2e tasks.
