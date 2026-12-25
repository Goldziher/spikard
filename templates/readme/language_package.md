<!-- markdownlint-disable MD033 MD041 -->
<div align="center">

<img src="https://raw.githubusercontent.com/Goldziher/spikard/main/docs/assets/spikard-banner.svg" alt="spikard - polyglot web toolkit" width="820">

**{{ name }}** — Part of the spikard polyglot web toolkit.

{{ description }}

{% include 'partials/badges.html.jinja' %}

[Install](#installation) · [Quick example](#quick-example) · [Features](#features) · [Docs]({{ docs_url }})

</div>

---

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases and not every binding is at the
> same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted at
> this stage — [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong,
> awkward, or missing.
{% include 'partials/tier.md.jinja' %}

## What this package provides

{% if language == "typescript" %}
- **Node.js-first TypeScript API** — NAPI-RS native bindings with generated types and full async/await support
{% elif language == "python" %}
- **Python-native async routing** — PyO3 bindings with async route handlers and typed request objects
{% elif language == "rust" %}
- **Canonical Rust implementation** — the core HTTP server used by all other bindings
{% elif language == "ruby" %}
- **Magnus-backed native extension** — routing and validation run in the Rust core
{% elif language == "php" %}
- **PHP extension** — native ext-php-rs bindings for the shared HTTP core
{% elif language == "elixir" %}
- **OTP-integrated Rustler bindings** — NIFs over the shared HTTP core
{% elif language == "ffi" %}
- **C ABI** — shared and static library surface for custom hosts
{% elif language == "go" %}
- **CGO-backed Go module** — links the `spikard-ffi` native library, prebuilt or built from source
{% elif language == "java" %}
- **JVM binding** — foreign function and memory API over the C FFI, no JNI
{% elif language == "csharp" %}
- **.NET async API** — P/Invoke bindings with async/await
{% elif language == "dart" %}
- **Flutter-compatible FFI** — Future and Stream APIs
{% elif language == "wasm" %}
- **Browser and server WASM** — wasm-bindgen for browsers, Node.js and Deno
{% elif language == "swift" %}
- **SwiftPM package** — swift-bridge over the shared HTTP core
{% elif language == "zig" %}
- **Zig wrapper** — explicit memory management over the C FFI
{% else %}
- **{{ name }}** — compiled from the shared Rust HTTP core via alef-generated bindings
{% endif %}

- **Type-safe routing** — HTTP definitions with path, query, body, and header validation across all bindings
- **Spec-driven codegen** — OpenAPI 3.0, AsyncAPI 3.0, GraphQL SDL, and JSON-RPC 2.0 support
- **Shared fixtures** — the [support matrix](https://goldziher.github.io/spikard/reference/support-matrix/) shows what each binding exports and which fixtures its suite passes
- **Tower middleware** — compression, rate limiting, timeouts, auth (JWT/API key), static files
- **Lifecycle hooks** — `onRequest`, `preValidation`, `preHandler`, `onResponse`, `onError`

## Installation

{% include 'partials/installation.md.jinja' %}

## Quick example

{% if language == "csharp" %}
```csharp
using System.Text.Json;
using Spikard;

await using var app = new App();
app.Config(ServerConfig.Default() with { Host = "127.0.0.1", Port = 8000 });

app.Get("/users/{id}", async (request, cancellationToken) =>
{
    if (request.PathParams["id"] == "0")
    {
        throw new SpikardHttpException(404, "There is no user 0");
    }
    await Task.Delay(10, cancellationToken);
    return new Response
    {
        Content = JsonSerializer.SerializeToElement(new { id = request.PathParams["id"] }),
    };
});

using var shutdown = new CancellationTokenSource();
Console.CancelKeyPress += (_, signal) =>
{
    signal.Cancel = true;
    shutdown.Cancel();
};
await app.RunAsync(shutdown.Token);
```

A handler that throws a `SpikardHttpException` answers with an RFC 9457 problem. Any other exception
answers with a 500 problem without its message. The token of a handler is cancelled when the client
disconnects.

{% elif snippets.quickstart %}
{{ snippets.quickstart | include_snippet(language) }}

{% elif snippets.hello_route %}
{{ snippets.hello_route | include_snippet(language) }}

{% else %}
This package has no tested example yet. The [support matrix]({{ docs_url }}/reference/support-matrix/) shows what it
exports and which tests it passes.

{% endif %}

## Features

| Feature | Support |
|---|---|
| **Type-safe routing** | Path, query, body, and header parameter validation |
| **Request extraction** | Typed structs for JSON, form data, multipart, and raw bodies |
| **Spec support** | OpenAPI 3.0 · AsyncAPI 3.0 · GraphQL SDL · JSON-RPC 2.0 |
| **Middleware** | Compression, rate limiting, timeouts, authentication, static files |
| **Lifecycle hooks** | Request, pre-validation, pre-handler, response, and error hooks |
| **WebSocket & SSE** | Bidirectional streams and server-sent events |
| **Error handling** | Consistent error responses across all bindings via ProblemDetails |
| **Fixture testing** | Shared JSON fixtures for behavioral consistency across languages |

<details>
<summary><strong>Routing</strong></summary>

{% if snippets.routing_basic %}
{{ snippets.routing_basic | include_snippet(language) }}
{% else %}
See the [routing guide]({{ docs_url }}/guides/routing/).
{% endif %}

</details>

<details>
<summary><strong>Validation</strong></summary>

{% if snippets.validation_basic %}
{{ snippets.validation_basic | include_snippet(language) }}
{% else %}
See the [validation guide]({{ docs_url }}/guides/validation/).
{% endif %}

</details>

<details>
<summary><strong>Middleware & configuration</strong></summary>

{% if snippets.middleware_basic %}
{{ snippets.middleware_basic | include_snippet(language) }}
{% else %}
See the [middleware guide]({{ docs_url }}/guides/middleware/).
{% endif %}

</details>

## Resources

- **[Repository]({{ repository }})** — source code, examples, and issues
- **[Contributing]({{ repository }}/blob/main/CONTRIBUTING.md)** — how to contribute

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
