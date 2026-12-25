# {{ name }}

{{ description }}

{% include 'partials/badges.html.jinja' %}

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases and not every binding is at the
> same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted at
> this stage — [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong,
> awkward, or missing.
{% include 'partials/tier.md.jinja' %}

## What this package provides

- **Codecs** — Kotlin data classes for the Spikard types, with the JSON mapping of the Rust core
- **Validation** — for example `CorsConfig.isOriginAllowed`, answered by the Rust core
- **Configuration** — the server, route, authentication and OpenAPI settings as typed values

It provides **no server**: there is no `App`, no route registration and no handler. For a server on the JVM use
[`dev.spikard:spikard-kotlin`]({{ repository }}/tree/main/packages/kotlin).

## Installation

Add the AAR to your Android module's `build.gradle.kts`:

```kotlin title="build.gradle.kts"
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

## Resources

- **[API reference]({{ docs_url }}/reference/api-kotlin-android/)** — types and functions of this package
- **[Repository]({{ repository }})** — source code, examples, and issues

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
