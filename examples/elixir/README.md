# Elixir examples

> [!WARNING]
> `hello-world`, `error-handling` and the handler test of `testing` do not work with the current source. They use
> `Spikard.Request`, which the package names `Spikard.Conn`. The handler test does not compile, so
> `mise run examples:elixir` and `mix test` without a file name fail for all examples.

Small applications that use the public API of the `spikard` package. Each directory holds the program (`app.exs`) and a
README with the command to run it and the expected output. All tests are in `test/`, where Mix expects them.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a JSON Schema |
| [auth](auth/) | JWT, role and API key checks per route |
| [error-handling](error-handling/) | RFC 9457 problem details |
| [testing](testing/) | A handler test and a test over a socket |

## Setup

The package needs Elixir 1.17 or later and Rust. `SPIKARD_BUILD` makes Mix build the native library instead of a download:

```bash
export SPIKARD_BUILD=1
cd examples/elixir
mix deps.get
```

Test all examples with `mise run examples:elixir`, which does these steps itself.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | A Tier 1 feature, and hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | A Tier 1 feature, and dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | A Tier 1 feature, and event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | A Tier 1 feature, and handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| Schema from a type | The `body` option of a route takes a JSON Schema, as a map or as JSON text | None |
| Agent tool server | A Tier 1 feature that no package has yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
