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

## Before anything is published

`publish.yaml` installs each Python wheel, Node binding and Ruby gem on its own platform and calls into it. A registry
job runs only when every build and test of its binding succeeded. To run the builds and tests without publishing,
dispatch **Publish Release** with `dry_run`.

## After publishing

The last job of `publish.yaml` calls **Test Published Packages**. It polls each registry for the version and for every
platform artifact, then installs the package from each registry that serves the version. One missing package does not
stop the tests of the others. The run fails when an item is missing or a test did not run.

To check a version from your machine:

```bash
python3 scripts/ci/release/verify_registries.py --version 1.0.0 --wait-minutes 0
python3 scripts/ci/release/verify_registries.py --version 1.0.0 --wait-minutes 0 pypi npm
```

Each `MISSING` line names a package or file that the registry does not serve. Rerun the failed jobs of the release
run. When a registry holds a broken version, fix the cause and release a new patch version: a registry never accepts
the same version twice.
