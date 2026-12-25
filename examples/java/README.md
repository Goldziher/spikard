# Java examples

> [!WARNING]
> The tests do not work with the current source. They need `Server`, `App.config` and `App.start`, which the package does
> not have, so `mise run examples:java` fails. The programs themselves use the existing API.

Small applications that use the public API of `dev.spikard:spikard`. Each directory holds the program (`Main.java`), its
tests (`test/`) and a README with the command to run it and the expected output.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [error-handling](error-handling/) | RFC 9457 problem details |
| [testing](testing/) | A handler test and a test over a socket |

## Setup

The package needs Java 25 or later and the C library. Build the library and install the package into the local Maven
repository once from the repository root:

```bash
cargo build --release --package spikard-ffi
mvn -f packages/java/pom.xml -DskipTests install
```

Test all examples with `mise run examples:java`, which does these steps itself.

## Request and response

A handler takes the request as JSON and returns the response as JSON. The keys of both are in snake case: `path_params`,
`query_params`, `validated_params`, `raw_body`, `status_code`. No key is in camel case. The C# package uses the same keys.
A response needs `status_code` and `headers`, which may be empty.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | A Tier 1 feature, and hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | A Tier 1 feature, and dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | A Tier 1 feature, and event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | A Tier 1 feature, and handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| Authentication | Outside the set of quickstarts for this binding | None |
| Validation | `RouteBuilder.requestSchemaJson(Object)` fails with a `SpikardRsException` for a JSON text and for a map: it passes the object to the C library without converting it | Not filed yet |
| Rejected route | `App.get` and the other registration methods return a number other than 0 instead of an exception | [#254](https://github.com/Goldziher/spikard/issues/254) |
| Agent tool server | A Tier 1 feature that no package has yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
