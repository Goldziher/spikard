{% import 'partials/facts.md.jinja' as facts %}
<!-- markdownlint-disable MD033 MD041 -->
<div align="center">

<img src="https://raw.githubusercontent.com/Goldziher/spikard/main/docs/assets/spikard-banner.svg" alt="spikard - polyglot web toolkit" width="820">

**Spikard for Python** — Type-safe async HTTP framework backed by Rust.

{{ description }}

{% include 'partials/badges.html.jinja' %}

[Install](#installation) · [Quick example](#quick-example) · [Async/await](#asyncawait-support) · [Docs]({{ docs_url }})

</div>

---

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases and not every binding is at the
> same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted at
> this stage — [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong,
> awkward, or missing.
{% include 'partials/tier.md.jinja' %}

## What you get

- **Sync and async handlers** — `def` and `async def` functions as route handlers
- **Validation** — The Rust core checks requests against the types of a handler before it runs
- **Spec-driven codegen** — The `spikard` CLI generates code from OpenAPI 3.0 and 3.1, AsyncAPI 3.0, GraphQL SDL, and OpenRPC
- **Tower middleware** — Compression, rate limiting, timeouts, JWT/API-key auth via the Rust core
- **Shared fixtures** — The [support matrix]({{ docs_url }}/reference/support-matrix/) shows what each binding exports and which fixtures its suite passes
- **No sidecar** — Calls the Rust core directly; no separate server process

## Installation

```bash
pip install spikard
```

**System requirements:** Python {{ facts.minimum.python }}+. The [support matrix]({{ docs_url }}/reference/support-matrix/) lists the platforms and test results.

## Quick example

{{ snippets.quickstart | include_snippet(language) }}

## Async/await support

A handler can be a `def` or an `async def` function. All async handlers share one asyncio event loop, so a blocking call in
one of them delays the others.

Save the example as `app.py` and run it:

{{ 'run_app.md' | include_snippet('python') }}

<details>
<summary><strong>Request handling</strong></summary>

{{ 'request_data.md' | include_snippet('python') }}

</details>

<details>
<summary><strong>Validation</strong></summary>

{{ 'validation_basic.md' | include_snippet('python') }}

</details>

<details>
<summary><strong>Middleware & configuration</strong></summary>

{{ 'middleware_basic.md' | include_snippet('python') }}

See the [middleware guide]({{ docs_url }}/guides/middleware/) for the per-route options.

</details>

## Features

| Feature | Details |
|---|---|
| **Handlers** | `def` and `async def` functions |
| **Validation** | Request validation from type hints, with converted arguments |
| **HTTP routing** | Path, query, body, and header parameter extraction |
| **Code generation** | OpenAPI 3.0 and 3.1 · AsyncAPI 3.0 · GraphQL SDL · OpenRPC, through the `spikard` CLI |
| **Middleware** | Compression · rate limiting · timeouts · auth, per route |
| **Validation errors** | `422` responses with RFC 9457 problem details |

## Resources

- **[Repository]({{ repository }})** — source code, examples, and contributing guide
- **[Python package]({{ repository }}/tree/main/packages/python)** — Python-specific examples and tests
- **[Issues]({{ repository }}/issues)** — bug reports and feature requests

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
