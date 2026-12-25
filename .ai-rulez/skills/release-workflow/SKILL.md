---
type: Playbook
title: Release Workflow
description: Release/publish the spikard Rust core crate and CLI end-to-end. Load when releasing or publishing spikard — cutting a new version, pushing the tag, and installing the released build locally. Covers version set via mise, CHANGELOG roll, the clean-tree precondition, GitHub release, local install, and artifact cleanup.
x-ai-rulez:
  kind: skill
  id: release-workflow
  metadata:
    name: release-workflow
---

# Spikard Release Workflow

Spikard is a Rust workspace (core library, `spikard-cli` and generated
bindings). `Cargo.toml` is the single source of truth for the version;
`mise run version:set` writes it there and into every binding manifest.

## 1. Set the version

```bash
mise run version:set X.Y.Z        # e.g. mise run version:set 0.7.0-rc.1
```

The task runs `alef sync-versions --set <version>` and then `mise run version:sync`,
which regenerates every alef output, builds the C header and the Dart bridge, and
updates the lockfiles that depend on the core crate. Bump variants also exist:
`mise run version:bump:patch`, `mise run version:bump:minor`, `mise run version:bump:major`.

`version:sync` does not touch the agent plugin. Regenerate it, or the
AI-Rulez validation workflow fails on version drift:

```bash
mise run plugin:generate
```

Verify:

```bash
mise run version:show
mise run version:check
mise run plugin:verify
```

The docs pages take the version from `Cargo.toml`, so no version in prose needs an edit. `mise run docs:check` compares
`README.md`, the Kotlin build file and `examples/java/pom.xml` with it.

## 2. Update the CHANGELOG

Move every `[Unreleased]` bullet in `CHANGELOG.md` into a new
`## [X.Y.Z] - YYYY-MM-DD` section with the headings Breaking / Added / Changed / Fixed / Internal, in this order.
Each Breaking entry links its section of a migration guide. Re-create an empty `[Unreleased]`. Never tag an empty
section. `mise run docs:claims:check` must pass.

## 3. Clean-tree precondition (hard gate)

Never release a dirty or failing tree.

```bash
mise run format:check      # formatting clean
mise run lint              # lint clean
mise run test              # Rust core tests pass
mise run alef:verify       # generated output is current
```

Use `mise run format` to apply formatting, then re-stage. For the cross-binding
gate, run `mise run test:all`. Validate the manifests with
`mise run publish:validate`. Fix any failure — do not release past it.

### Benchmark results

If the release publishes benchmark results, go through the checklist in `testing_data/bench/published/README.md` first.
In particular, the commit of the run must contain "Pass request bodies as bytes and build host objects directly in
bindings" and "Validate request bodies without cloning the instance". Then run:

```bash
mise run bench:page
```

## 4. Commit, tag, and publish the GitHub release

```bash
git tag vX.Y.Z COMMIT
git push origin vX.Y.Z
```

`COMMIT` is the merged release commit on `main`, with its three `ci-ok` checks green. The pushed tag starts
`.github/workflows/publish.yaml`. It builds and checks every package before it publishes any, and it creates the GitHub
release with the CHANGELOG section as its text. Do not run `gh release create`, and never move a tag. To rehearse, start
the workflow by hand: such a run publishes nothing.

Follow `docs/contributing/releasing.md` for the release branch, the Swift bundle checksum and the approvals.

## 5. Install the released CLI locally

```bash
mise run rust:cli:install
```

Installs the `spikard` binary from the workspace. `mise run rust:cli:build` only
builds it, to `target/release/spikard`. Confirm that `which spikard` and
`spikard --version` reflect X.Y.Z.

## 6. Clean up build artifacts

```bash
mise run clean        # cargo clean + alef clean + rm -rf dist/ .alef/ caches
```

`mise run clean` runs `cargo clean` (removing `target/` to reclaim space) plus
`alef clean` and removes `dist/`, `.alef/`, and language caches.

## Anti-patterns

- Setting the version without running `mise run plugin:generate` afterwards.
- Hand-editing `version` in `Cargo.toml` or any binding manifest instead of
  `mise run version:set`.
- Releasing a dirty or lint/test-failing tree.
- Running `gh release create` by hand; the publish workflow creates the release.
- AI attribution in commit/tag/release text.
