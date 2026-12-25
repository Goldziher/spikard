# C# examples

> [!WARNING]
> These programs do not work with the current source. They use handlers with a `Request` and a `Response`, `RunAsync` and
> `SpikardHttpException`, which the package does not have.

Small applications that use the public API of the `Spikard` package. Each directory holds the program (`Program.cs`) and a
README with the command to run it and the expected output. All tests are in `tests/`, because a test project cannot be part of
a program.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a JSON Schema |
| [error-handling](error-handling/) | RFC 9457 problem details from `SpikardHttpException` |
| [testing](testing/) | A test of the logic and a test over a socket |

## Setup

The package needs .NET 10 and the C library. Build the library once from the repository root. The projects copy it from
`target/release`:

```bash
cargo build --release --package spikard-ffi
```

Test all examples with `mise run examples:csharp`, which does these steps itself.

## Request and response

A handler takes a `Request` and returns a `Response`, so it sees no JSON envelope. When a `Response` or a `RequestData` is
serialized, its keys are in snake case, such as `status_code` and `path_params`. The Java package uses the same keys.
`Request.ReadBody<T>` matches the keys of the body in camel case, and in any case.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | A Tier 1 feature, and hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | A Tier 1 feature, and dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | A Tier 1 feature, and event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | A Tier 1 feature, and handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| Authentication | Outside the set of quickstarts for this binding | None |
| Schema from a type | `RouteBuilder.RequestSchemaJson` takes JSON text only | None |
| Request in a unit test | `Request` has no public constructor | Not filed yet |
| Agent tool server | A Tier 1 feature that no package has yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
