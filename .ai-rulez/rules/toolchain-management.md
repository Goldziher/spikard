---
type: Decision
title: Toolchain Management
x-ai-rulez:
  kind: rule
  id: toolchain-management
  metadata:
    priority: high
---

- `mise.toml` and the committed `mise.lock` pin every tool and language; install with `mise install`, never ad hoc (`brew`, `apt`, `cargo install`, `go install`, `rustup`, sdkman) in setup tasks or CI.
- The one exception is ai-rulez: never pinned, always the latest release (org ADR-0015, ADR-0017): `npx -y ai-rulez@latest` in tasks and hooks (poly's `npm` channel), the `setup-ai-rulez` action in CI.
- Every `uses:` ref is a full 40-character commit SHA with a trailing version comment (`# v7.0.1`), never a tag or a branch: ADR 0036 of this repository, against org ADR-0008 and ADR-0019. `mise run ci:workflows:check` fails on any other ref. Dependabot moves the SHA and the comment in one grouped pull request a week (`.github/dependabot.yml`); gau keeps the pin style too (`.gh-actions-updater.toml`).
- Rust's channel, components and targets stay in `rust-toolchain.toml`; `rust` is never in `mise.toml`.
- Follow the `xberg-io/toolchains` baseline tag in `toolchains.toml`, deviating only by a reasoned override there. Change versions with `toolchains.py sync` and `mise lock`; never hand-edit `mise.lock`.
- CI: the `xberg-io/actions` `setup-mise` action and the `check-toolchain` gate. Kept on their setup actions: PHP, Swift, Android SDK/NDK, Dart/Flutter, BEAM (until evaluated) and the lock gaps (`dotnet`, `rust`; `aws-cli`, `bats`, `ruby` on Windows; `cargo-sort` on linux-arm64). Procedures: the shared skill on mise toolchains.

<!-- ~keep Local override of the shared xberg-cicd rule: the same text without R, and with actions pinned by SHA. -->
