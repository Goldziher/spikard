{% import 'partials/facts.md.jinja' as facts %}
<!-- markdownlint-disable MD033 MD041 -->
<div align="center">

<img src="https://raw.githubusercontent.com/Goldziher/spikard/main/docs/assets/spikard-banner.svg" alt="spikard - polyglot web toolkit" width="820">

**Spikard for Go** — Type-safe HTTP framework backed by Rust.

Go bindings for the spikard polyglot web toolkit. Backed by the Rust core via cgo.

{% include 'partials/tier.md.jinja' %}

{% include 'partials/badges.html.jinja' %}

[Install](#installation) · [Quick example](#quick-example) · [Native library](#native-library) · [Docs]({{ docs_url }})

</div>

---

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases and not every binding is at the
> same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted at
> this stage — [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong,
> awkward, or missing.

## What you get

- **Go module over Rust core** — Route definitions, request extraction, validation, and middleware through Go structs and errors
- **Prebuilt native library** — `cmd/setup` downloads and verifies `spikard-ffi`; a source build can link it statically
- **Shared fixtures** — The [support matrix](https://goldziher.github.io/spikard/reference/support-matrix/) shows what each binding exports and which fixtures its suite passes

## Installation

```bash
go get {{ package_name }}@latest
```

**System requirements:** Go {{ facts.minimum.go }}+, CGO enabled (default). You need the `spikard-ffi` native library to build — see [Native library](#native-library).

## Quick example

> [!WARNING]
> This program does not build today. The server API (`TypedApp`, `Request` and `HTTPError`) is behind the build tag
> `spikard_server_abi`, and calls handler functions that the C ABI does not have yet
> ([#253]({{ repository }}/issues/253)). The default build of the module has no application to serve routes with.
> The program shows the API that is planned to work once those functions exist.

{{ snippets.quickstart | include_snippet(language) }}

In this API, `ctx` ends when the client disconnects, and an `HTTPError` answers with an RFC 9457 problem. Any other
error, and a panic, answers 500 without the error text.

## Native library

The Go module links the `spikard-ffi` native library. The prebuilt download links dynamically, so the
binary needs the library when it runs. Build from source to link it statically.

<details>
<summary><strong>Option 1: Download pre-built (dynamic)</strong></summary>

Run in the package that imports the module:

```bash
go run {{ package_name }}/cmd/setup
go build
```

`cmd/setup` downloads the shared library for your platform from the release, verifies its SHA-256
checksum, and writes `spikard_cgo_link.go`, which holds the linker flags. Do not commit that file, and
run the command again after you upgrade the module. An unsupported platform fails with the list of
published ones.

The binary loads the shared library at run time:

- **Linux and macOS:** the linker flags set an rpath to the per-user cache that holds the library. The
  binary does not start on a machine or for a user without that cache; install the library there too.
- **Windows:** `cmd/setup` copies the DLL into the package directory. Put the DLL next to the
  executable, or its directory on `PATH`.

</details>

<details>
<summary><strong>Option 2: Build from source (static)</strong></summary>

```bash
git clone https://github.com/Goldziher/spikard.git
cd spikard
cargo rustc -p spikard-ffi --release --crate-type staticlib -- --print native-static-libs
```

This builds only `target/release/libspikard_ffi.a` and prints the system libraries it needs as
`native-static-libs`. In your package, pass both to the linker:

```bash
CGO_LDFLAGS="-L/path/to/spikard/target/release -lspikard_ffi <native-static-libs>" go build
```

If the directory also holds the shared library, for example after `cargo build`, the linker prefers it.
Copy the `.a` file to a directory of its own in that case.

</details>

<details>
<summary><strong>Development (monorepo)</strong></summary>

```bash
# Build the FFI library
cargo build -p spikard-ffi --release

cd packages/go
go build -v
```

</details>

## Features

| Feature | Details |
|---|---|
| **HTTP routing** | Type-safe route definitions with parameter validation |
| **Middleware** | Via FFI bridge to Rust middleware stack (compression, rate limiting, auth) |
| **Native library** | Prebuilt shared library through `cmd/setup`, or a static library built from source |
| **Validation errors** | `422` responses with RFC 9457 problem details |
| **Error handling** | `HTTPError` answers with RFC 9457 problem details; `errors.As` finds `AppError`, `SchemaError` and `GraphQLError` |

## Troubleshooting

| Issue | Fix |
|---|---|
| `undefined reference to 'spikard_...'` | The library is older than the module. Run `cmd/setup` again, or rebuild it |
| `cannot find -lspikard_ffi` | Native library missing. Run `go run {{ package_name }}/cmd/setup`, or build it from source |
| `cannot open shared object file` or `Library not loaded` | The binary cannot find the shared library at run time. See [Native library](#native-library) |

## Resources

- **[Repository]({{ repository }})** — source code, examples, and contributing guide
- **[Go package]({{ repository }}/tree/main/packages/go)** — Go-specific examples and tests
- **[Issues]({{ repository }}/issues)** — bug reports and feature requests

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
