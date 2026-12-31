---
status: accepted
date: 2026-12-31
decision-makers: ["Project maintainers"]
---

# Link the Go native library dynamically only

## Context and Problem Statement

The Go module links the `spikard-ffi` native library through cgo, and `cmd/setup` downloads that library from a GitHub release. The `cmd/setup` that alef generates has a `-link static` option. The option reads `native-static-libs.txt` from the release archive and fails without it. No CI job used the option, so nothing showed that the published archives contain the file. The Go README also described a static build from source. Does Spikard support a static link of the Go native library?

## Decision Drivers

- ADR 0036 asks for installers that are tested against the staged artifacts before publish.
- An option of the installer must work on the platforms that have a prebuilt library.
- A documented build must run in CI.

## Considered Options

- Dynamic link only: remove `-link` and the static source build from the Go README
- Keep `-link static`, put `native-static-libs.txt` into the archive of every platform and test a static link in CI
- Keep the option and the documentation untested

## Decision Outcome

Chosen option: "Dynamic link only: remove `-link` and the static source build from the Go README", because the static link of `cmd/setup` could not work on every platform and no CI job ran it or the source build.

- `cmd/setup` has no `-link` option. It links the shared library.
- The Go README documents the prebuilt shared library and no static build from source.
- An application ships the shared library with its binary.
- `spikard-alef-ext` removes the option from the `cmd/setup` that alef generates. Generated files are not edited by hand.

This decision covers the Go package. It does not change the crate types of `spikard-ffi`.

### Consequences

- Good, because the installer offers one link mode, and it is the one that the release checks run.
- Bad, because a Go binary that uses Spikard needs the shared library at run time.
- Bad, because a script that passes `-link`, with any value, must drop the flag. The migration guide says so.

### Confirmation

The tests of `crates/spikard-alef-ext/src/emit/go_native.rs` run the rewrite of `cmd/setup`, and the generator fails when the option that it replaces is not in the template of alef exactly once.

## Pros and Cons of the Options

### Dynamic link only: remove `-link` and the static source build from the Go README

- Good, because no untested path is left.
- Bad, because a user loses the documented way to a binary that carries the library.

### Keep `-link static`, put `native-static-libs.txt` into the archive of every platform and test a static link in CI

- Good, because a user could link the library into the binary.
- Bad, because every platform needs the file in its archive and a static link leg in CI.

### Keep the option and the documentation untested

- Good, because nothing changes.
- Bad, because the option can fail for a user without a failure in CI.

## More Information

- ADR 0036.
- [Migration guide](../migration/v0.x-to-v1.0.md#go-native-library-setup).
- Decided in [#465](https://github.com/Goldziher/spikard/issues/465).
