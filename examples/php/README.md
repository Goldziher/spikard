# PHP examples

> [!WARNING]
> These programs do not work with the current source. They use the class `Spikard\App` and its method `registerRoute`; the
> `App` of the package is global and has no such method.

Small applications that use the public API of the `goldziher/spikard` package. Each directory holds the program
(`app.php`), its tests (`tests/`) and a README with the command to run it and the expected output.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a class |
| [auth](auth/) | JWT, role and API key checks per route |
| [error-handling](error-handling/) | Path parameters and RFC 9457 problem details |
| [testing](testing/) | A handler test and a test over a socket |

## Setup

The package needs PHP 8.3 or later and the native extension. The tests need the `curl` extension. Build both once from
the repository root:

```bash
cargo build --release --manifest-path crates/spikard-php/Cargo.toml --features extension-module
composer --working-dir=examples/php install
```

Add the library to `php.ini`. On Linux it is `libspikard_php.so`, on macOS `libspikard_php.dylib`:

```ini
extension=/path/to/spikard/crates/spikard-php/target/release/libspikard_php.so
```

Without that line, run a program with `php -d extension=<path> <program>`, and set `SPIKARD_PHP_EXTENSION=<path>` for the
tests.

Test all examples with `mise run examples:php`, which does these steps itself.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Lifecycle hooks | A Tier 1 feature, and hooks can be registered only in Rust | [#235](https://github.com/Goldziher/spikard/issues/235) |
| Dependency injection | A Tier 1 feature, and dependencies can be registered only in Rust | [#236](https://github.com/Goldziher/spikard/issues/236) |
| SSE | A Tier 1 feature, and event producers can be written only in Rust | [#237](https://github.com/Goldziher/spikard/issues/237) |
| WebSocket | A Tier 1 feature, and handlers can be written only in Rust | [#238](https://github.com/Goldziher/spikard/issues/238) |
| Request in `get`, `post` and the other verb methods | They pass at most the body to the handler. `registerRoute` passes the whole request as an array | [#231](https://github.com/Goldziher/spikard/issues/231) |
| Constraints on a value | The schema of a class holds only names and types. `RouteBuilder::requestSchemaJson` takes a full JSON Schema | [#231](https://github.com/Goldziher/spikard/issues/231) |
| Agent tool server | A Tier 1 feature that no package has yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
