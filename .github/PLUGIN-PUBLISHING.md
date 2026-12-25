# Plugin distribution

The manual `plugin-artifacts.yaml` workflow verifies the selected checkout's generated bundles and requires its core version to match the existing release tag. GitHub marketplace indexes pin the checkout's immutable commit; archives attach to the selected release. No new product tag or release is created.

Four jobs must succeed: packaging, the GitHub archive, npm OpenCode/Pi, and a Hermes wheel on PyPI. With `plugins-only`, the archive job is skipped. Each registry job checks versions, public exports and native plugin freshness before invoking the idempotent publisher. Published versions are skipped by the shared publisher; they are never overwritten. The final report rejects failed, cancelled or skipped jobs; it accepts the skipped archive job only with `plugins-only`.

| Distribution | Package | Required GitHub trusted-publisher claims |
| --- | --- | --- |
| npm | `@goldziher/opencode-spikard` | Owner `Goldziher`, repository `spikard`, workflow `plugin-artifacts.yaml`, environment `plugins` |
| PyPI | `spikard-hermes-plugin` | Owner `Goldziher`, repository `spikard`, workflow `plugin-artifacts.yaml`, environment `pypi` |

Both registry jobs use GitHub-hosted runners and `id-token: write`; credentials are obtained through OIDC. Configure the `plugins` and `pypi` GitHub environments with required reviewers, and the registry-side trust records, before dispatching publication. The workflow verifies actual npm tarball resources and builds the wheel with the normalized PEP 440 version derived from the release tag.

Both packages are published: npm and PyPI had version 0.17.2 on 2026-12-25. The package `@spikard/cli`, which the plugin starts through `npx`, returned HTTP 404 on npm on that day. Publish it before a plugin release that depends on it.

For npm, a maintainer of the package adds the trusted publisher in the package settings, with the exact claims above. The [npm documentation](https://docs.npmjs.com/trusted-publishers/) describes the claims and supported runners.

For PyPI, an owner of the project adds the trusted publisher on its Publishing page, with the claims above. The [PyPI documentation](https://docs.pypi.org/trusted-publishers/adding-a-publisher/) explains that setup.

Do not manually modify generated npm or wheel manifests. Change native `plugin/.ai-rulez` authoring, regenerate and export with `mise run plugin:generate`, then verify and review the resulting committed artifacts before dispatching.
