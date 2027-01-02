<!-- markdownlint-disable MD033 MD041 -->
<div align="center">

<img src="https://raw.githubusercontent.com/Goldziher/spikard/main/docs/assets/spikard-banner.svg" alt="spikard - polyglot web toolkit" width="820">

**{{ name }}** — Part of the spikard polyglot web toolkit.

{{ description }}

{% include 'partials/tier.md.jinja' %}

{% include 'partials/badges.html.jinja' %}

[Install](#installation) · [Quick example](#quick-example) · [Features](#features) · [Docs]({{ docs_url }})

</div>

---

{% if tier is defined and tier == 3 %}
> [!IMPORTANT]
> **This package is experimental.** Its API changes between releases, without a migration path. Feedback is
> wanted: [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong, awkward, or
> missing.

{% else %}
> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases and not every binding is at the
> same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted at
> this stage — [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong,
> awkward, or missing.

{% endif %}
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
- **.NET binding** — P/Invoke over the C FFI, with async handlers
{% elif language == "dart" %}
- **Flutter-compatible FFI** — Future and Stream APIs
- **Typed server API** — `App` takes `Request` to `Response` handlers and throws a `SpikardException` on failure
{% elif language == "wasm" %}
- **WebAssembly module** — wasm-bindgen classes for browsers, Node.js and Deno
{% elif language == "swift" %}
- **SwiftPM package** — swift-bridge over the shared HTTP core; Apple Silicon only on macOS and in the iOS simulator
{% elif language == "zig" %}
- **Zig wrapper** — explicit memory management over the C FFI
- **Module root** — `@import("spikard")` exports `App` (with `App.Request`, `App.Response` and `App.Error`), `RouteBuilder`, and the configuration and data types
{% else %}
- **{{ name }}** — compiled from the shared Rust HTTP core via alef-generated bindings
{% endif %}

{% if server is defined and not server %}
- **Configuration types** — server, CORS, compression, rate limit, authentication, and OpenAPI settings
- **Validation** — the CORS origin and method checks of the Rust core
- **Problem details** — build and serialize RFC 9457 errors

There is no server in this package: it has no application, route, or handler API.
{% else %}
- **Routing** — path, query, header and body validation in the Rust core
{% if codegen is defined and codegen %}
- **Spec-driven codegen** — the `spikard` CLI generates code from OpenAPI 3.0 and 3.1, AsyncAPI 3.0, GraphQL SDL, and OpenRPC
{% endif %}
- **Shared fixtures** — the [support matrix](https://goldziher.github.io/spikard/reference/support-matrix/) shows what each binding exports and which fixtures its suite passes
- **Middleware** — compression, rate limiting, timeouts and auth (JWT/API key) from the Rust core
{% if lifecycle_hooks is defined and lifecycle_hooks %}
- **Lifecycle hooks** — `on_request`, `pre_validation`, `pre_handler`, `on_response`, `on_error`
{% endif %}
{% endif %}

## Installation

{% include 'partials/installation.md.jinja' %}

## Quick example

{% if snippets.quickstart %}
{{ snippets.quickstart | include_snippet(language) }}

{% if language == "csharp" %}
A handler that throws a `SpikardHttpException` answers with an RFC 9457 problem. Any other exception
answers with a 500 problem without its message. The token of a handler is cancelled when the client
disconnects, the request times out or the server stops.

{% endif %}
{% elif snippets.hello_route %}
{{ snippets.hello_route | include_snippet(language) }}

{% elif server is defined and not server %}
See the [API reference]({{ docs_url }}/reference/api-{{ language | replace("_", "-") }}/).

{% else %}
This package has no tested example yet. The [support matrix]({{ docs_url }}/reference/support-matrix/) shows what it
exports and which tests it passes.

{% endif %}

## Features

{% if server is defined and not server %}
| Feature | Support |
|---|---|
| **Configuration types** | Server, CORS, compression, rate limit, authentication, and OpenAPI settings |
| **Validation** | CORS origin and method checks |
| **Problem details** | RFC 9457 errors, serialized to JSON |

{% else %}
| Feature | Support |
|---|---|
| **Routing** | Path, query, body, and header parameter validation |
{% if request_data is defined %}
| **Request data** | {{ request_data }} |
{% endif %}
{% if codegen is defined and codegen %}
| **Code generation** | OpenAPI 3.0 and 3.1 · AsyncAPI 3.0 · GraphQL SDL · OpenRPC, through the `spikard` CLI |
{% endif %}
| **Middleware** | Compression, rate limiting, timeouts, authentication |
{% if language == "rust" %}
| **Static files** | Directories served by the HTTP server |
{% endif %}
{% if lifecycle_hooks is defined and lifecycle_hooks %}
| **Lifecycle hooks** | Request, pre-validation, pre-handler, response, and error hooks |
{% endif %}
{% if websocket_sse is defined and websocket_sse %}
| **WebSocket & SSE** | Answers to WebSocket messages, and server-sent events |
{% endif %}
| **Validation errors** | `422` responses with RFC 9457 problem details |

The [support matrix]({{ docs_url }}/reference/support-matrix/) lists what this package exports and which fixtures its
suite passes.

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

{% endif %}
## Resources

- **[Repository]({{ repository }})** — source code, examples, and issues
- **[Contributing]({{ repository }}/blob/main/CONTRIBUTING.md)** — how to contribute

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
