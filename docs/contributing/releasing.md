# Releasing

`platforms.toml` at the repository root lists the platforms, the packages built for them and the registries they are
published to. The build matrices, the registry check and the [platform support](../reference/platform-support.md) page
all follow it. [ADR 0036](../adr/0036-verify-releases-before-publishing-and-define-the-platform-matrix.md) has the
reasons.

## Change a platform

1. Edit `platforms.toml`.
2. Change the matrix in `.github/workflows/publish.yaml`, and the package metadata the check names.
3. Render the support page and run the check:

   ```bash
   uv run --no-project --with PyYAML==6.0.3 python scripts/ci/release/check_platforms.py --write-docs
   mise run ci:workflows:check
   ```

A Tier 1 binding builds every target with `support = "required"`. The check rejects an exception for it. A Tier 2 or
Tier 3 binding can list a target under `unsupported`, with the reason.

The check also compares each version in `runtimes` with the versions that **Test Published Packages** installs on, and
`glibc` with the runner, container or option that the Linux build uses.

## How a release runs

`publish.yaml` starts when a version tag is pushed. Each stage starts only when every job of the stage before it
succeeded.

1. **Prepare.** The tag must match the version in `Cargo.toml`, its commit must be on `main`, a
   [tag ruleset](#protect-the-tags) must exist, and the four `ci-ok` checks of that commit must be green. The job waits up
   to an hour for checks that still run. The version needs a section in `CHANGELOG.md`, and `README.md`,
   `packages/kotlin/build.gradle.kts` and `examples/java/pom.xml` must name it. The docs pages take the version from
   `Cargo.toml` when the site is built.
2. **Build.** Every package is built and saved as a workflow artifact. Each Python wheel, Node binding and Ruby gem is
   installed on its own platform and called.
3. **Gate.** The saved files must be exactly the files that `platforms.toml` expects. A missing, empty, duplicate or
   unexpected file stops the release. The gate then signs a build provenance attestation for the files it lists. Two
   things are outside it: **Prepare Swift Bundle** attests the Swift bundle, and the Dart package as a whole has no
   attestation. Of its files, only the native libraries and `pubspec.yaml` are attested.
4. **Publish.** crates.io, PyPI, npm, RubyGems, Maven Central, NuGet and pub.dev get the saved files. Two registries
   build again from the tagged commit: `cargo publish` packages the crates itself, and Maven Central needs signatures.
5. **Verify.** Every registry must serve the version with every platform artifact, and the package must install and run.
6. **Publish what depends on the GitHub release.** Hex, Packagist and the Go module tag come last because their packages
   download files from the GitHub release. Between this stage and the next, those files are not available yet. The PHP
   library of the same version is pushed in this stage, with its tag, to the read-only repository
   [`Goldziher/spikard-app`](https://github.com/Goldziher/spikard-app)
   ([ADR 0045](../adr/0045-publish-the-php-library-from-a-read-only-split-repository.md)).
7. **GitHub release.** It is created as a draft with the changelog section of the version as its text, gets every file and
   `SHA256SUMS`, and becomes public.
8. **After the release.** The Swift branch is written, and the remaining packages are installed and tested. For a stable
   version, the Homebrew formula and its bottles are written too.

Pushing the tag already shows the PHP version on Packagist when its GitHub webhook is on. The webhook does not wait for
the gate.

## Rehearse a release

Run **Publish Release** by hand on any branch. It builds everything, runs the gate and publishes nothing. With
`fail_build`, the WebAssembly build fails on purpose, and every job after the builds must be skipped.

**Release Rehearsal** goes further. It runs every Monday on `main`, and by hand on any branch. It starts **Publish Release**
as above, counts the files of each registry, and verifies the attestation of every file except a Swift bundle that it built
itself. Then it installs the packages from these files, through a registry on the runner where one exists, and runs the
published-package tests. A failure opens an issue, or adds a comment to the open one.

It has no secret and no identity token, so it cannot publish. The run summary says for each registry whether it is
rehearsed locally, as a dry run or not at all. This prints the same table:

```bash
python3 scripts/ci/release/rehearsal.py plan
```

Until the version is tagged, a rehearsal uses the Swift bundle that `Package.swift` pins and fails when the sources have
changed since. Once the tag exists, it builds its own bundle, which has no attestation.

## Release a version

1. On a release branch, run `mise run version:set VERSION`. It updates every manifest and lockfile, renders
   `README.md` again, and stops at the first step that fails. Then run `mise run docs:check`. The lockfile of `test_apps/rust`
   stays behind: it needs the new version from crates.io. `spikard-graphql` is a preview crate and stays below 1.0. The
   task derives its version from 1.0.0-rc.1 on: 1.0.0-rc.1 becomes 0.100.0-rc.1, and 1.2.3 becomes 0.102.3.
2. Move the entries of `[Unreleased]` in `CHANGELOG.md` below a new heading `## [VERSION] - YYYY-MM-DD`. A section with a
   breaking change needs a `### Migration` text or a link to a page in `docs/migration/`. Use absolute links, because
   GitHub shows the text on the release page. This prints the release text, or the reason why it is refused:

   ```bash
   python3 scripts/ci/release/changelog.py
   ```

3. Run **Prepare Swift Bundle** on that branch. SwiftPM reads the checksum of the bundle from the `Package.swift` at the
   tag, so the bundle exists before the tag does. The run summary prints the command that pins the checksum:

   ```bash
   python3 scripts/ci/release/swift_bundle.py pin --version VERSION --checksum CHECKSUM
   ```

4. Commit `Package.swift`. Run the workflow again if a Rust source or `Cargo.lock` changes afterwards, also when a merge
   brings the change: the release refuses a bundle built from other sources. It compares the contents, so a squash merge
   is fine. GitHub keeps the bundle for 90 days. `alef generate` can put the
   placeholder back, so check the file before you merge.
5. [Rehearse](#rehearse-a-release) on the branch, then merge it.
6. Check that the four `ci-ok` checks of the merged commit are green. A later push to `main` does not cancel them. The
   release refuses a failed or cancelled check, so re-run its workflow on that commit:

   ```bash
   gh run list --commit COMMIT
   gh run rerun RUN_ID
   ```

7. Tag the merged commit and push the tag:

   ```bash
   git tag vVERSION COMMIT
   git push origin vVERSION
   ```

8. Approve the `release` environment when GitHub asks. It asks for each publish stage, for the GitHub release, for the
   Swift branch and each Homebrew step after it, and in the separate **Publish pub.dev** run.
9. Publish the two [agent plugin packages](#set-up-trusted-publishing) and attach the plugin archive to the release.
   `publish.yaml` does not do this:

   ```bash
   gh workflow run plugin-artifacts.yaml --ref vVERSION -f tag=vVERSION
   ```

## Release candidates

Release at least one candidate before a minor or major version, with a version such as `1.0.0-rc.1`. A candidate goes
through the same stages and reaches every registry except Homebrew: the tap has one formula, which stays at the last stable
version. npm gives the candidate the dist-tag `next`, and the GitHub release is marked as a prerelease.

Before you tag it:

- [ ] **Release Rehearsal** on the release branch is green, and **Publish Release** with `fail_build` skips every job after
  the builds.
- [ ] For the first candidate of 1.0: the scheduled rehearsals of the last two weeks are green.

  ```bash
  gh run list --workflow release-rehearsal.yaml --event schedule --limit 2
  ```

- [ ] `mise run docs:check` passes, and you have read the output of `changelog.py`.
- [ ] `Package.swift` has the checksum of a bundle built from this branch.
- [ ] **Agent Evaluation** has run on the release branch for Python, TypeScript and Ruby, and you have downloaded its three
  files `agent-eval-LANGUAGE.json`. In each one `complete` and `control_is_lower` are true. The threshold is 80% of the
  attempts with `llms-full.txt` (`pass_threshold` in `scripts/evals/tasks.toml`). The evaluation is advisory: a language
  below the threshold does not stop the candidate, but each failed topic needs an open documentation issue or a reason in
  the release notes. `scripts/evals/README.md` explains the result.
- [ ] A trusted publisher exists at crates.io, PyPI, RubyGems and pub.dev for every package in
  [Set up trusted publishing](#set-up-trusted-publishing). These four have no stored token to fall back on.
- [ ] The stored tokens in [Tokens that stay](#tokens-that-stay) are valid, and an owner of each one can be reached.
- [ ] For the first release after a pipeline change: a maintainer who did not write this page has followed it in the
  rehearsal, and the page has their corrections.

After it is released:

- [ ] Every job of the run is green, including the published-package tests. A candidate skips the Homebrew jobs, and
  with them **Verify every install channel of the CLI**, which needs the bottles. Check the CLI by hand.
- [ ] `verify_registries.py` finds nothing missing, and `gh attestation verify` accepts one file of the release.
- [ ] `npm view @spikard/node dist-tags` shows the candidate as `next` and not as `latest`.
- [ ] The GitHub release has the three result files of the agent evaluation, and its text states the attempted and passed
  tasks per language: `gh release upload vVERSION agent-eval-python.json agent-eval-typescript.json agent-eval-ruby.json`.

Release the final version from the same commits. It gets a new version number and a new build; a candidate is never
renamed.

### Stages at the registries

The gate replaces a staging registry: files are tested before any registry gets them. Two registries can also hold a
version back. The pipeline does not use this for a final version:

- **npm.** A version published with another dist-tag than `latest` is not installed by default. To make `next` the default,
  or to go back to an older version:

  ```bash
  npm dist-tag add @spikard/node@VERSION latest
  npm dist-tag add @spikard/node-wasm@WASM_VERSION latest
  npm dist-tag add @spikard/cli@VERSION latest
  ```

  `WASM_VERSION` is explained in [Which version a registry has](#which-version-a-registry-has). From 1.0.0 it is a
  pre-release, so the pipeline publishes `@spikard/node-wasm` as `next` also for a stable release.

- **Maven Central.** The Central Portal can hold a validated deployment until a maintainer publishes or drops it. This
  project publishes at once: `autoPublish` is on in `packages/java/pom.xml`, and the Gradle builds use the task that
  releases. A deployment that failed validation is in the portal under **Deployments** and can be dropped there.

## When a release fails

- **Before the publish stage**, nothing is published, except what Packagist reads from the tag through its webhook. For a
  flaky failure, choose **Re-run failed jobs**. Otherwise fix the cause and release the next version. A re-run uses the
  workflow and the sources of the tagged commit, so it cannot pick up a fix.
- **In or after the publish stage**, choose **Re-run failed jobs** in the same run. The jobs use the same saved files and
  skip what a registry already serves. GitHub allows this for 30 days, and the artifacts are kept as long.
- **When a registry holds a broken version**, that version is burned. Fix the cause and release the next patch version, also
  when only one registry is affected. Then withdraw the broken version as described below.
- When **Publish pub.dev** failed, re-run that run first, then the failed jobs of the release. It publishes only from the
  run of the release tag, and only when the gate of that run passed.

There is no input that publishes a version again. The inputs `republish`, which moved the tag, and
`force_republish` are gone: a new build under an old number has other contents than the first one. **Re-run failed jobs** is the only retry.
(The `plugins-only` input of **Plugin release artifacts** publishes a plugin package only when its registry lacks the
version.)

"Release the next patch version" has two limits:

- A release comes from a commit on `main`. There is no release from a maintenance branch.
- The npm publish action refuses to move a dist-tag to an older version. From 1.0.0, `@spikard/node-wasm` uses `next` for
  stable releases and candidates alike. After a candidate of a newer minor or major version, a patch of the older line
  therefore fails in **Publish npm (WASM)**, and the workflow has no input that allows it.

Never move or delete a published tag; release a new version instead. Go, SwiftPM and Packagist read the tag, and the Go checksum database keeps the first
content it saw. The old pipeline moved `v*` to add the Swift checksum; pinning the checksum before the tag replaces that.
`scripts/ci/release/github.py` creates each other ref once and fails when the ref exists at another commit.

## Withdraw a version

Release the fixed version first, then withdraw the broken one, so that users have something to upgrade to. Withdraw it at
every registry that has it, and say so in its GitHub release and in `CHANGELOG.md`. No registry lets you upload other
contents for a version, except Hex within its short time limit. Never publish a broken version again under the same
number: burn it and release the next patch version.

A secret that reached a package stays leaked, also after you withdraw it. Revoke the secret first.

If a broken npm release must stop being the default before the fix is out, point `latest` back at the last good version:

```bash
npm dist-tag add @spikard/node@PREVIOUS latest
npm dist-tag add @spikard/cli@PREVIOUS latest
```

Do the same for `@spikard/node-wasm` when its broken version is `latest`.

### Which version a registry has

A candidate has its own number everywhere, spelled `X.Y.Zrc1` at PyPI and `X.Y.Z.pre.rc.1` at RubyGems. A stable release
from 1.0.0 on does not have one number everywhere
([ADR 0026](../adr/0026-tier-the-language-bindings-for-v1-0-0.md), `scripts/ci/release/tier_versions.py`):

| Published as | Where |
| --- | --- |
| `X.Y.Z` | PyPI, `@spikard/node`, `@spikard/cli`, RubyGems, crates.io (except `spikard-graphql`), Packagist, SwiftPM, the GitHub release and its files, Homebrew |
| `X.Y.Z-rc.100` | Hex, Go (`packages/go/vX.Y.Z-rc.100`), the three Maven packages, NuGet, pub.dev, `@spikard/node-wasm` |

Use the number of the registry in the commands below. A binding that is promoted to Tier 1 moves to the first row.

### Commands and limits

Only the Hex limits were checked against the registry's documentation, and the npm, cargo and gem commands against the
help of the tools. The time limits and rules of the other registries were not checked again. Read the registry's current
policy before you delete anything.

| Registry | Withdraw | Delete a version |
| --- | --- | --- |
| crates.io | `cargo yank --version VERSION CRATE` for each crate; `--undo` reverts it. From 1.0.0-rc.1 on, `spikard-graphql` needs its own version: 0.102.3 for release 1.2.3. Lockfiles keep working. There is no separate deprecation | No |
| PyPI | Yank, on the website only: project, **Releases**, **Options**, **Yank**. Exact pins keep working | On the website. A file name cannot be used again |
| npm | `npm deprecate PACKAGE@VERSION "MESSAGE"` for each package; an empty message reverts it. Move `latest` as shown above | `npm unpublish PACKAGE@VERSION` within 72 hours, if no other package depends on it. Avoid it |
| RubyGems | `gem yank spikard -v VERSION`, and again with `--platform PLATFORM` for each platform gem. There is no separate deprecation | `gem yank` removes the file. The version cannot be used again |
| Maven Central | Not possible | No |
| NuGet | Unlist: `dotnet nuget delete PACKAGE VERSION --source https://api.nuget.org/v3/index.json --api-key KEY`. Deprecate, on the website: **Manage package**. Exact versions still restore | No. The command above only unlists |
| pub.dev | Retract, on the website only: package, **Admin**, within 7 days. It can be restored within 7 days | No |
| Hex | `mix hex.retire spikard VERSION invalid --message "MESSAGE"`; `--unretire` reverts it. A retired version still resolves, with a warning | `mix hex.publish --revert VERSION` within 60 minutes of the version, or within 24 hours of the package's first release. Reverting the only version deletes the package |
| Packagist | Not possible for one version of `goldziher/spikard` or `goldziher/spikard-app`. They list the Git tags, which stay | No. It would need the tag deleted |
| Go | Add `retract vVERSION // REASON` to `packages/go/go.mod` and release that in the next version. See [below](#go-retraction) | No. The module proxy keeps it |
| SwiftPM | Not possible. The tag and the `release/swift/VERSION` branch stay | No |
| Zig, C FFI and CLI archives | `gh release edit vVERSION --prerelease --notes-file FILE`, with a warning above the old text | Do not delete files: Zig, Elixir, PHP and Homebrew users download them by checksum |
| Homebrew | Releasing the next stable version replaces the formula in `Goldziher/homebrew-tap`. Before that, revert the commits `spikard VERSION` and `spikard VERSION: add bottle DSL` in the tap | Not needed |

`PACKAGE` at npm is `@spikard/node`, each of its platform packages, `@spikard/node-wasm`, and `@spikard/cli` with its platform packages. The plugin packages `@goldziher/opencode-spikard` (npm) and `spikard-hermes-plugin` (PyPI) are withdrawn in the same way when they are affected. At NuGet it is `Spikard` and
each `Spikard.runtime.*` package. The three Maven packages are `dev.spikard:spikard`, `dev.spikard:spikard-kotlin` and
`dev.spikard:spikard-android`.

You need your own account at the registry. The [owner table](#tokens-that-stay) and the trusted publisher settings are
for the pipeline and do not help here. Which maintainers have such an account is not recorded.

### Go retraction

The `go` command reads retractions from the `go.mod` of the latest version of the module, and it counts a release version
as later than every pre-release. While Go is Tier 2, its versions from 1.0.0 are pre-releases, and the tags of the 0.x
releases under `packages/go/` are release versions. A `retract` line in a new `-rc.100` version therefore does not reach users.
This follows from the rules of the `go` command and was not tried on a published module. Until it is solved, announce a
broken Go version in the GitHub release and in `CHANGELOG.md`.

## Check a published version

**Test Published Packages** can be run by hand for any version. To check the registries from your machine:

```bash
python3 scripts/ci/release/verify_registries.py --version VERSION --wait-minutes 0
python3 scripts/ci/release/verify_registries.py --version VERSION --wait-minutes 0 pypi npm
```

Each `MISSING` line names a package or file that the registry does not serve.

To check where a file was built, use its attestation. It works for a release file, a wheel and an npm package:

```bash
gh release download vVERSION --repo Goldziher/spikard --pattern 'spikard-c-ffi-*'
gh attestation verify spikard-c-ffi-VERSION-linux-x86_64.tar.gz --repo Goldziher/spikard

pip download spikard==VERSION --no-deps
gh attestation verify spikard-VERSION-*.whl --repo Goldziher/spikard

npm pack @spikard/node@VERSION
gh attestation verify spikard-node-VERSION.tgz --repo Goldziher/spikard
```

The Swift bundle and the Homebrew bottles have an attestation too. The Dart package has none. The crates and the Maven packages on their registries
are built again when they are published, so the attestation of the saved copy does not cover them.

## Set up the repository

These steps need a maintainer, and this page does not claim that they are done.

**Before the first tag**, register the trusted publishers at crates.io, PyPI, RubyGems and pub.dev. The workflow has no
token for them, so the release fails there while the other registries already serve the version. npm and NuGet still
accept the stored token, and the registries under [Tokens that stay](#tokens-that-stay) need theirs.

A release is refused until the tag ruleset exists. Until the environment exists, nobody is asked for approval.

### Protect the tags

```bash
gh api repos/Goldziher/spikard/rulesets --method POST --input scripts/ci/release/tag_ruleset.json
python3 scripts/ci/release/tag_protection.py Goldziher/spikard
```

The ruleset forbids moving or deleting `v*` and `packages/go/v*` tags. The second command checks it, and so does the
**Prepare** job of a release. Neither can see who may bypass the ruleset, so leave that list empty.

Creating a tag stays allowed, which the release needs for `packages/go/v*`.

### Protect the publish jobs

1. Under **Settings, Environments**, open or create `release`. GitHub creates it without protection when a job first uses
   it.
2. Add the maintainers as required reviewers and allow only the tag pattern `v*` to deploy.
3. Save each secret of the table below in the environment, then delete the repository secret with the same name.
4. Add the same reviewers to the environments `plugins` and `pypi`, and allow only `main` and the tag pattern `v*` to
   deploy. The jobs of **Plugin release artifacts** use them.

### Set up trusted publishing

Each registry gets the owner `Goldziher`, the repository `spikard` and the environment `release`. The workflow is
`publish.yaml`, except for pub.dev and the two agent plugin packages.

| Registry | Where | Packages |
| --- | --- | --- |
| crates.io | Crate, Settings, Trusted Publishing | `spikard`, `spikard-cli`, `spikard-codegen`, `spikard-core`, `spikard-ffi`, `spikard-graphql`, `spikard-http` |
| PyPI | Project, Publishing | `spikard` |
| npm | Package, Settings, Trusted publisher | `@spikard/node`, `@spikard/node-wasm`, `@spikard/cli` and each package in `optionalDependencies` of `crates/spikard-node/package.json` and `crates/spikard-cli/npm/package.json` |
| RubyGems | Gem, Trusted publishers | `spikard` |
| NuGet | Account `nhirschfeld`, Trusted Publishing | One policy for the package owner; it covers `Spikard` and `Spikard.runtime.*` |
| pub.dev | Package, Admin, Automated publishing | `spikard`, with the workflow `publish-pubdev.yaml` and publishing from `workflow_dispatch` enabled |

crates.io and npm accept a trusted publisher only for a package that exists. Publish the first version of a new one, such
as the npm packages for musl or of the CLI, with a token.

npm and NuGet use the stored token while it exists. After one release with trusted publishing, delete
`NPM_TOKEN`, `NUGET_API_KEY` and any unused `CARGO_REGISTRY_TOKEN`, and revoke them at the registry.

The two plugin packages have their own publishers, for the workflow `plugin-artifacts.yaml`:

| Registry | Package | Environment |
| --- | --- | --- |
| npm | `@goldziher/opencode-spikard` | `plugins` |
| PyPI | `spikard-hermes-plugin` | `pypi` |

### Tokens that stay

These registries have no trusted publishing that this pipeline can use. A maintainer fills in the owner and the date.

| Secret | Used for | Owner | Rotate by |
| --- | --- | --- | --- |
| `HEX_API_KEY` | Hex package and docs | not recorded | not recorded |
| `CENTRAL_USERNAME`, `CENTRAL_PASSWORD` | Maven Central | not recorded | not recorded |
| `GPG_PRIVATE_KEY`, `GPG_PASSPHRASE` | Maven Central signatures | not recorded | not recorded |
| `PACKAGIST_USERNAME`, `PACKAGIST_TOKEN` | Packagist update | not recorded | not recorded |
| `HOMEBREW_TOKEN` | Push to `Goldziher/homebrew-tap` | not recorded | not recorded |
| `NPM_TOKEN` | npm, while it exists; see [above](#set-up-trusted-publishing) | not recorded | not recorded |
| `NUGET_API_KEY` | NuGet, while it exists | not recorded | not recorded |
| `SPIKARD_APP_DEPLOY_KEY` | Push to `Goldziher/spikard-app` | not recorded | not recorded |

`SPIKARD_APP_DEPLOY_KEY` is the private half of an SSH key without a passphrase. Its public half is a deploy key of
`Goldziher/spikard-app` with write access, so the key can write to that repository only. Save it in the `release`
environment.

`mise run ci:workflows:check` fails when a publish workflow uses a secret that this page does not name.

## Change the workflow

`mise run ci:workflows:check` runs `scripts/ci/release/check_release_flow.py`. It lets each build job fail in turn and
checks that no publish job would run. It also checks the permissions and environment of each job, that no workflow
moves a ref, and that some job uploads every artifact that another one downloads. A new build job must be listed in
`needs` of the `gate` job.
