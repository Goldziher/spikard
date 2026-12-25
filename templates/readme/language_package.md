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
- **JVM binding** — Panama FFM over the C FFI
{% elif language == "csharp" %}
- **.NET binding** — P/Invoke over the C FFI
{% elif language == "kotlin" %}
- **Kotlin coroutines** — JVM binding with data classes and suspend functions
{% elif language == "dart" %}
- **Flutter-compatible FFI** — Future and Stream APIs
{% elif language == "wasm" %}
- **WebAssembly module** — wasm-bindgen for browsers, Node.js and Deno
{% elif language == "swift" %}
- **SwiftPM package** — swift-bridge over the shared HTTP core
{% elif language == "zig" %}
- **Zig wrapper** — explicit memory management over the C FFI
{% else %}
- **{{ name }}** — compiled from the shared Rust HTTP core via alef-generated bindings
{% endif %}

{% if language == "wasm" %}
- **Codecs, validation and configuration types** — this package has no server
{% else %}
- **Routing** — path, query, header and body validation in the Rust core
{% endif %}
{% if language in ["typescript", "ruby", "php", "elixir", "rust"] %}
- **Spec-driven codegen** — the `spikard` CLI generates code from OpenAPI 3.0 and 3.1, AsyncAPI 3.0, GraphQL SDL, and OpenRPC
{% endif %}
- **Shared fixtures** — the [support matrix](https://goldziher.github.io/spikard/reference/support-matrix/) shows what each binding exports and which fixtures its suite passes
{% if language != "wasm" %}
- **Middleware** — compression, rate limiting, timeouts and auth (JWT/API key) from the Rust core
{% endif %}
{% if language == "rust" %}
- **Lifecycle hooks** — `on_request`, `pre_validation`, `pre_handler`, `on_response`, `on_error`
{% endif %}

## Installation

{% include 'partials/installation.md.jinja' %}

## Quick example

{% if snippets.quickstart %}
{{ snippets.quickstart | include_snippet(language) }}

{% elif snippets.hello_route %}
{{ snippets.hello_route | include_snippet(language) }}

{% else %}
This package has no tested example yet. The [support matrix]({{ docs_url }}/reference/support-matrix/) shows what it
exports and which tests it passes.

{% endif %}

## Features

{% if language == "wasm" %}
The [support matrix]({{ docs_url }}/reference/support-matrix/) lists what this package exports.
{% else %}
| Feature | Support |
|---|---|
| **Routing** | Path, query, body, and header parameter validation |
{% if language in ["typescript", "ruby", "php", "elixir", "rust"] %}
| **Code generation** | OpenAPI 3.0 and 3.1 · AsyncAPI 3.0 · GraphQL SDL · OpenRPC, through the `spikard` CLI |
{% endif %}
| **Middleware** | Compression, rate limiting, timeouts, authentication |
{% if language == "rust" %}
| **Static files** | Directories served by the HTTP server |
| **Lifecycle hooks** | Request, pre-validation, pre-handler, response, and error hooks |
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
