---
type: Playbook
title: Release Workflow
description: Release/publish the spikard Rust core crate and CLI end-to-end. Load when releasing or publishing spikard — cutting a new version, tagging, running `gh release create`, and installing the released build locally. Covers version set via mise, CHANGELOG roll, the clean-tree precondition, GitHub release, local install, and artifact cleanup.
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

Then update the versions typed in prose: the `docs-and-project-metadata` rule lists the files.

## 2. Update the CHANGELOG

Move every `[Unreleased]` bullet in `CHANGELOG.md` into a new
`## [X.Y.Z] - YYYY-MM-DD` section (grouped Added / Changed / Fixed / Removed).
Re-create an empty `[Unreleased]`. Never tag an empty section.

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

## 4. Commit, tag, and publish the GitHub release

```bash
git add -A
git commit -m "chore(release): X.Y.Z"
git tag -a vX.Y.Z -m "vX.Y.Z"
git push origin main
git push origin vX.Y.Z
gh release create vX.Y.Z --title "vX.Y.Z" --generate-notes
```

Add `--prerelease` for RC/beta tags. Use `--notes-file` from the new CHANGELOG
section instead of `--generate-notes` when the changelog entry is richer. A bare
`git tag` is not a release — always run `gh release create`. Publishing the release
starts `.github/workflows/publish.yaml`, which builds every platform and publishes to
the registries. A `workflow_dispatch` run with `dry_run` builds without publishing.

ADR 0036 (proposed) moves verification of every artifact ahead of the first publish.
Until that ships, check the publish run and each registry by hand.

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
- Tagging without `gh release create`.
- AI attribution in commit/tag/release text.
