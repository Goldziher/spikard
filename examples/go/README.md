# Go examples

> [!WARNING]
> These programs do not work with the current source. They use `Request`, `HTTPError` and handlers with three parameters,
> which the package does not have.

Small applications that use the public API of `github.com/Goldziher/spikard/packages/go`. Each directory holds the program
(`main.go`), its tests (`main_test.go`) and a README with the command to run it and the expected output.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a struct |
| [error-handling](error-handling/) | RFC 9457 problem details from `HTTPError` |
| [testing](testing/) | A handler test and a test over a socket |

## Setup

The package needs Go 1.27 or later, cgo and the C library. Build the library once from the repository root and tell cgo
where it is:

```bash
cargo build --release --package spikard-ffi
export CGO_LDFLAGS="-L$PWD/target/release -Wl,-rpath,$PWD/target/release"
```

A program outside this repository gets the library with `go run github.com/Goldziher/spikard/packages/go/cmd/setup`.

Test all examples with `mise run examples:go`, which does these steps itself.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | A Tier 1 feature, and hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | A Tier 1 feature, and dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | A Tier 1 feature, and event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | A Tier 1 feature, and handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| Authentication | Outside the set of quickstarts for this binding | None |
| Constraints on a value | The schema of a struct holds only names and types | None |
| Agent tool server | A Tier 1 feature that no package has yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
