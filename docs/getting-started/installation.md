# Installation

Spikard ships a Rust core plus 14 language bindings. Install only what you need.
The [support matrix](../reference/support-matrix.md) shows the tier, oldest runtime version and platforms of each binding,
and the fixtures its test suite passes.

## Install by binding

From 1.0.0, the Tier 2 and Tier 3 bindings publish most of their packages as pre-releases, which package managers
install only when you name the version. The commands below name it where that is needed. See
[binding tiers](../concepts/versioning.md#binding-tiers).

=== "Python"

    ```bash
    pip install {{ package.python }}
    ```

=== "TypeScript / Node"

    ```bash
    pnpm add {{ package.node }}
    ```

=== "Ruby"

    ```bash
    gem install {{ package.ruby }}
    ```

    A platform without a precompiled gem builds the extension from source, which requires Rust.

=== "PHP"

    Install the `spikard_php` extension with [PIE](https://github.com/php/pie):

    ```bash
    pie install {{ package.php }}
    ```

    The `Spikard\App` class is a PHP library in `packages/php`. Composer does not install it from Packagist, because
    the package there is the extension. Clone the repository at the release tag of your extension and add the
    directory as a path repository:

    ```bash
    git clone --depth 1 --branch <release-tag> https://github.com/Goldziher/spikard.git vendor-src/spikard
    composer config repositories.spikard path vendor-src/spikard/packages/php
    composer require {{ package.php }}:@dev
    ```

=== "Elixir"

    Add to your `mix.exs` dependencies:

    ```elixir title="mix.exs"
    {:{{ package.elixir }}, "{{ requirement.elixir }}"}
    ```

    A platform without a precompiled NIF builds it from source, which requires Rust.

=== "Go"

    ```bash
    go get {{ package.go }}@v{{ published.go }}
    ```

    The module links the `spikard-ffi` library, which it does not contain. In the directory of the package that imports
    the module, download the library and write the linker flags, then build:

    ```bash
    go run {{ package.go }}/cmd/setup
    go build
    ```

    `cmd/setup` writes `spikard_cgo_link.go`, which is specific to your machine, so do not commit it. Run the command
    again after an upgrade.

=== "Java"

    Add to `pom.xml`:

    ```xml
    <dependency>
        <groupId>dev.spikard</groupId>
        <artifactId>spikard</artifactId>
        <version>{{ published.java }}</version>
    </dependency>
    ```

=== "C#"

    ```bash
    dotnet add package {{ package.csharp }} --version {{ published.csharp }}
    ```

=== "Kotlin"

    Add to `build.gradle.kts`:

    ```kotlin title="build.gradle.kts"
    implementation("{{ package.kotlin }}:{{ published.kotlin }}")
    ```

    The artifact adds `suspend` handlers and a route DSL to `{{ package.java }}`, which it depends on.

=== "Dart"

    Add to `pubspec.yaml`:

    ```yaml
    dependencies:
      {{ package.dart }}: ^{{ published.dart }}
    ```

=== "Swift"

    Add to `Package.swift`:

    ```swift title="Package.swift"
    .package(url: "https://github.com/Goldziher/spikard.git", from: "{{ version }}")
    ```

    The [support matrix](../reference/support-matrix.md#bindings) lists what the package needs and is built for. The iOS simulator build is arm64 only, so it needs an Apple Silicon Mac.

=== "Zig"

    Add to your `build.zig.zon`. `zig fetch` downloads the release and writes its URL and hash:

    ```bash
    zig fetch --save=spikard https://github.com/Goldziher/spikard/releases/download/v{{ version }}/spikard-zig-v{{ version }}.tar.gz
    ```

    The tarball bundles the C library. The [support matrix](../reference/support-matrix.md#bindings) lists the platforms.

=== "C"

    Download the prebuilt C library and header of `spikard-ffi` from [GitHub Releases](https://github.com/Goldziher/spikard/releases). The archive is `spikard-c-ffi-<version>-<platform>.tar.gz`.

    ```c
    #include "spikard.h"
    // Link against libspikard.so / libspikard.dylib / spikard.dll
    ```

=== "WebAssembly"

    ```bash
    pnpm add {{ package.wasm }}@{{ published.wasm }}
    ```

    This package has codecs, validation and configuration types. It has no server.

=== "Rust"

    ```bash
    cargo add {{ package.rust }}
    ```

    The [minimum supported Rust version](../concepts/versioning.md#minimum-supported-rust-version) has its own policy.

## Before you expose a service

The server listens on `127.0.0.1:8000` and serves plain HTTP. See [Deployment](../guides/deployment.md#bind-address) for
the bind address in containers, TLS and a security checklist.

## CLI

Install the CLI for code generation, schema validation and the [MCP server](../mcp.md):

```bash
brew install goldziher/tap/spikard    # needs Homebrew
cargo binstall spikard-cli            # needs cargo and cargo-binstall
npm install -g @spikard/cli           # needs Node.js, and a release that publishes the package
```

The npm package is not in the registry yet.

Each of them installs a prebuilt binary, so none compiles Rust. The [releases page](https://github.com/Goldziher/spikard/releases)
has the same binaries as archives named `spikard-cli-<version>-<target>`: unpack one and put `spikard` on your `PATH`.
[Platform support](../reference/platform-support.md) lists the platforms that have a binary and the oldest glibc.

## Local repo setup

The repo uses `uv` to manage Python deps and pnpm for JavaScript:

```bash
# install all languages + hooks
mise run setup

# or only the Python/Node deps needed for docs
uv sync --group docs --group doc --no-install-workspace
pnpm install --frozen-lockfile
```

When working on docs locally, run `mise run docs:serve` to launch Zensical with live reload.
