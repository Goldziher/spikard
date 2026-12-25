# Plugin distribution

The manual `plugin-artifacts.yaml` workflow verifies the selected checkout's generated bundles and requires its core version to match the existing release tag. GitHub marketplace indexes pin the checkout's immutable commit; archives attach to the selected release. No new product tag or release is created.

Three distribution jobs must succeed: GitHub archives, npm OpenCode/Pi, and a Hermes wheel on PyPI. Each registry job checks versions, public exports and native plugin freshness before invoking the idempotent publisher. Published versions are skipped by the shared publisher; they are never overwritten. The final report rejects failed, cancelled or skipped jobs.

| Distribution | Package | Required GitHub trusted-publisher claims |
| --- | --- | --- |
| npm | `@goldziher/opencode-spikard` | Owner `Goldziher`, repository `spikard`, workflow `plugin-artifacts.yaml`, environment `release` |
| PyPI | `spikard-hermes-plugin` | Owner `Goldziher`, repository `spikard`, workflow `plugin-artifacts.yaml`, environment `release` |

Both registry jobs use GitHub-hosted runners and `id-token: write`; credentials are obtained through OIDC. Configure the `release` GitHub environment and the registry-side trust records before dispatching publication. The environment must let the ref that starts the workflow deploy: `main` for a `plugins-only` run, which is refused from any other ref. [Protect the publish jobs](../docs/contributing/releasing.md#protect-the-publish-jobs) has the settings. The workflow verifies actual npm tarball resources and builds the wheel with the normalized PEP 440 version derived from the release tag.

Both packages are published: `@goldziher/opencode-spikard` on npm and `spikard-hermes-plugin` on PyPI. Their version is that of the workspace at the time of the dispatch, so a registry package can be older than the checkout.

An authorized maintainer configures the trusted publisher of each package with the exact claims above, in the npm package settings and in the publishing settings of the PyPI project. The [npm](https://docs.npmjs.com/trusted-publishers/) and [PyPI](https://docs.pypi.org/trusted-publishers/) documentation describe the claims and the supported runners.

Do not manually modify generated npm or wheel manifests. Change native `plugin/.ai-rulez` authoring, regenerate and export with `mise run plugin:generate`, then verify and review the resulting committed artifacts before dispatching.
