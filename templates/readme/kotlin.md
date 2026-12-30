# {{ name }}

{{ description }}

{% include 'partials/tier.md.jinja' %}

{% include 'partials/badges.html.jinja' %}

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases, so it is not yet recommended for production.
> [Open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong, awkward, or missing.

## What this package provides

An extension of the Java artifact `dev.spikard:spikard`, which it depends on. It adds:

- **Route DSL** — `App.routes { get("/path") { … } }`
- **`suspend` handlers** — they run on a coroutine dispatcher of your choice, `Dispatchers.Default` by default
- **Request helpers** — path parameters, query parameters and the JSON body as Kotlin types
- **`respond`** — a response from a Kotlin value

The server, the per-route options and the configuration types are those of the Java artifact. The server calls a
handler on a thread of its blocking pool, and that thread waits until the handler returns.

## Installation

{% include 'partials/installation.md.jinja' %}

The JVM needs the flag `--enable-native-access=ALL-UNNAMED` to load the native library without a warning.

## Quick example

```kotlin
import dev.spikard.App
import dev.spikard.respond
import dev.spikard.routes
import dev.spikard.serve
import kotlinx.coroutines.runBlocking

data class User(val id: Long, val name: String)

fun main() = runBlocking {
    App().use { app ->
        app.routes {
            get("/users/{id}") { request -> respond(User(request.pathParam("id"), "Ada")) }
            post("/users") { request -> respond(request.body<User>(), status = 201) }
        }
        // Listens on 127.0.0.1:8000 unless app.config(...) sets another address.
        app.serve()
    }
}
```

A value that is missing or has the wrong type is answered with a 422 problem document, any other exception with a 500
response that does not repeat its message.

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
