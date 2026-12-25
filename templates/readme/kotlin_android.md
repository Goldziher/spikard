# {{ name }}

{{ description }}

{% include 'partials/badges.html.jinja' %}

> [!IMPORTANT]
> **spikard is experimental and pre-1.0**, and this package is one of its experimental bindings: it gives no
> compatibility guarantee between releases.

## What this package provides

- **Codecs** — Kotlin data classes for the Spikard types, with the JSON mapping of the Rust core
- **Validation** — for example `CorsConfig.isOriginAllowed`, answered by the Rust core
- **Configuration** — the server, route, authentication and OpenAPI settings as typed values

It provides **no server**: there is no `App`, no route registration and no handler. For a server on the JVM use
[`dev.spikard:spikard-kotlin`]({{ repository }}/tree/main/packages/kotlin).

## Installation

```kotlin
dependencies {
    implementation("{{ package_name }}:{{ version }}")
}
```

The AAR holds the native library for `arm64-v8a` and `x86_64` and needs Android API level 24.

## Quick example

```kotlin
import dev.spikard.CorsConfig

val cors = CorsConfig(allowedOrigins = listOf("https://example.com"))
check(cors.isOriginAllowed("https://example.com"))
```

## Development

`gradle test` builds the JNI library for the host with cargo and runs the unit tests on the JVM. It needs the Android
SDK, but no device and no NDK.

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
