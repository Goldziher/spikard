---
status: proposed
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Verify releases before publishing and define the platform matrix

## Context and Problem Statement

One version is published to about fifteen registries. Seven of the last eight publish runs failed, leaving registries on different versions: npm at 0.17.1, the Kotlin artifact at 0.17.0-rc.11, no PHP binaries for 0.17.2, RubyGems source-only. Publishing starts after the GitHub release is already public, one job force-moves a published tag, and the Go installer requests artifact names the release does not produce. There is no definition of supported platforms, so wheels, napi prebuilds and native libraries each cover a different set. Actions are pinned by tag, publish jobs hold broad permissions and long-lived tokens, and only npm has provenance. The `main` branch has no required checks and is currently red. What does a trustworthy release look like?

## Decision Drivers

- A user must never see a version on one registry that is missing on another.
- A published artifact must be traceable to a commit and a workflow run.
- "Supported platform" must be one list that the build, the docs and the tests share.

## Considered Options

- Staged release: build and verify everything, publish in one gated step, announce last
- Keep per-registry jobs and add retries
- Release each binding independently with its own version

## Decision Outcome

Chosen option: "Staged release: build and verify everything, publish in one gated step, announce last", because partial releases come from publishing while building.

- **Stages.** One workflow, triggered by a tag on a commit whose required checks are green: build every artifact for every platform; install each from a local or staging registry and run its real-binding suite (ADR 0034); only when every artifact exists and passes, publish to all registries; run the published-package tests; then create the GitHub release. Tags are never moved. Several registries are immutable, so a release cannot be undone; the guarantee is that nothing is published until everything is built and verified. A registry that fails after others succeeded is retried from the saved artifacts, following a written recovery runbook; if it cannot be completed, a patch release follows.
- **Platform matrix.** One file lists the supported targets: Linux x86_64 and aarch64 for glibc and musl, macOS aarch64, Windows x86_64, with macOS x86_64 best effort. Tier 1 bindings ship prebuilt artifacts for all supported targets, Tier 2 for Linux glibc, macOS aarch64 and Windows where the binding's toolchain allows (ADR 0026). The file also lists supported language runtime versions. Build jobs, installers, the docs support page and package metadata are generated from or checked against it.
- **Naming and checksums.** Native artifact names follow one scheme with a checksum file; installers such as the Go setup command are tested against the staged artifacts before publish.
- **Notices.** Prebuilt artifacts include the third-party licence notices of the crates they link.
- **Supply chain.** Actions are pinned by commit SHA. Publish jobs use trusted publishing or short-lived tokens where the registry supports it, with per-job minimal permissions and a protected environment. Every artifact has a build provenance attestation; npm provenance and PyPI attestations are on.
- **Branch protection.** `main` requires the CI workflows and disallows bypass. `cargo deny`, `cargo semver-checks` and the API snapshots (ADR 0027) are required checks.
- **Coordinates.** Package names come from one table shared by the workflow, the scaffolds and the docs. The Go module path is the one `packages/go/go.mod` declares, `github.com/Goldziher/spikard/packages/go`, released with `packages/go/vX.Y.Z` tags; the documented `go get github.com/Goldziher/spikard` cannot resolve without a root module and is corrected everywhere, including the project rules. Swift releases use a version-specific manifest or a dedicated tag series instead of rewriting a published tag.
- **Changelog.** Each release has user-facing notes with a breaking-changes section and a migration guide when the section is not empty.

### Consequences

- Good, because a missing artifact or a wrong name is found before anything is public.
- Good, because the platform claims in READMEs become checkable.
- Bad, because a release takes longer and one failing platform blocks all registries.
- Bad, because some registries cannot be staged or yanked cleanly, so the final step still needs a rehearsed recovery procedure.

### Confirmation

A release rehearsal against test registries runs on a schedule and before each release candidate. The published-package tests fail if any registry's latest version differs from the tag. A check fails the build when a workflow references an action by tag.

## Pros and Cons of the Options

### Staged release: build and verify everything, publish in one gated step, announce last

- Good, because failure happens before anything is public.
- Bad, because it is slower.

### Keep per-registry jobs and add retries

- Good, because little changes.
- Bad, because retries do not fix a missing artifact or a wrong name.

### Release each binding independently with its own version

- Good, because one binding cannot block another.
- Bad, because the bindings wrap one core and users rely on matching versions across languages.

## More Information

- ADR 0026, ADR 0027, ADR 0034.
- `.github/workflows/publish.yaml`, `.github/workflows/test-published-packages.yaml`.
- Tracking epic: [#279](https://github.com/Goldziher/spikard/issues/279).
