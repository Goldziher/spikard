---
status: proposed
date: 2026-12-31
decision-makers: ["Project maintainers"]
---

# Publish the PHP library from a read-only split repository

## Context and Problem Statement

Packagist serves one package for each repository root. The root `composer.json` of this repository has the type `php-ext`, which PIE needs to install the `spikard_php` extension. The class `Spikard\App`, which every PHP example uses, is a Composer library in `packages/php` with the same package name, so Packagist does not serve it. After `pie install goldziher/spikard` a user has to clone the repository and add a path repository, and so does a project from `spikard init` ([#464](https://github.com/Goldziher/spikard/issues/464)). How is the library published?

## Decision Drivers

- The documented commands must work without a clone of this repository, and `composer install` must work in a starter project.
- The library and the extension are one API and must have the same version (ADR 0036).
- Static analysis, IDEs and stack traces should see `Spikard\App` as ordinary PHP source.
- PHP is a Tier 2 binding (ADR 0026), so the solution should add little code and maintenance.

## Considered Options

- A read-only split repository for `packages/php`, published as its own package
- The PHP classes inside the extension
- A Composer repository served from the documentation site
- Keep the clone and the path repository

## Decision Outcome

Chosen option: "A read-only split repository for `packages/php`, published as its own package", because it is the usual way to publish a Composer library from a monorepo, and it publishes the class as it is today.

| Part | Package | Source | Install |
| --- | --- | --- | --- |
| Extension | `goldziher/spikard` (unchanged) | This repository | `pie install goldziher/spikard` |
| Library | `goldziher/spikard-app` | `Goldziher/spikard-app`, written by the release | `composer require goldziher/spikard-app` |

- `packages/php` stays the only source of the library. The split repository is read-only: it takes no issues and no pull requests, and only the release writes to it.
- `scripts/ci/release/php_library.py` builds the split tree (`src/`, the licence, a README and a manifest without development settings) and pushes it with the tag of the release. A tag is never moved (ADR 0036).
- The published library requires `ext-spikard_php` at exactly its own version, so Composer selects the library that matches the installed extension.
- The release publishes the library in the same stage as the extension, and the Packagist registry check covers both packages.
- The scaffold of `spikard init --lang php` requires `goldziher/spikard-app` and `ext-spikard_php`, and `test_apps/php` installs the library from Packagist.

Until the split repository and the Packagist package exist, no page, scaffold or release job names them. The order is:

1. The repository owner creates `Goldziher/spikard-app`, gives the `release` environment a deploy key that can write to that repository only, and names the secret in `docs/contributing/releasing.md`.
2. The release gets a job that runs `php_library.py`. The first release after that creates the content, and the owner submits the repository to Packagist once.
3. When Packagist serves the package, `platforms.toml`, the Packagist update, the published-package tests, the scaffold, `test_apps/php`, the installation page, the init page and the PHP README change to the new commands.

The root `composer.json` keeps its `autoload` entry for work inside this repository. Composer does not install a `php-ext` package as a dependency, so the entry reaches no user.

### Consequences

- Good, because users install both parts from a registry, and the library stays plain PHP that tools can read.
- Good, because an extension and a library of different versions cannot be installed together.
- Bad, because a user runs two commands.
- Bad, because the release depends on one more repository, one more Packagist package and one more credential.
- Bad, because the first release needs steps by hand, and the documentation changes only after it.

### Confirmation

In a clean container, `pie install goldziher/spikard` and `composer require goldziher/spikard-app` are followed by `new \Spikard\App()`, and `composer install` works in a new PHP starter. The registry check fails when either package lacks the version. `scripts/tests/test_php_library.py` checks the split tree, the version requirement and that a tag is not moved.

## Pros and Cons of the Options

### A read-only split repository for `packages/php`, published as its own package

- Good, because Composer resolves the library and its extension requirement in the usual way.
- Good, because no runtime code changes.
- Bad, because it needs an external repository, package and credential.

### The PHP classes inside the extension

- Good, because PIE alone is enough, and there is one package, one version and no new account.
- Bad, because `App` either has to be written again in Rust, with its reflection and request adapter, or the extension has to evaluate embedded PHP source at the start of every request.
- Bad, because static analysis and IDEs then need a stub that repeats the class.

### A Composer repository served from the documentation site

- Good, because it needs no second GitHub repository.
- Bad, because every project has to add the repository to its `composer.json`, and the release has to build and keep the package index.

### Keep the clone and the path repository

- Good, because nothing changes.
- Bad, because it does not meet the drivers.

## More Information

- ADR 0026 (tiers) and ADR 0036 (release stages and coordinates).
- `composer.json`, `packages/php/composer.json`, `.github/workflows/publish.yaml`.
