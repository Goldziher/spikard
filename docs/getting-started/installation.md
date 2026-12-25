# Installation

Spikard ships a Rust core plus 14 language bindings. Install only what you need; every binding shares the same runtime behavior.

## Install by binding

=== "Python"

    ```bash
    pip install spikard
    ```

    Requires Python ≥ 3.11. Wheels ship for CPython 3.11–3.13 on Linux (amd64, arm64), macOS (amd64, arm64), and Windows.

=== "TypeScript / Node"

    ```bash
    pnpm add @spikard/node
    ```

    Requires Node ≥ 22. Prebuilt binaries available for Linux, macOS, and Windows.

=== "Ruby"

    ```bash
    gem install spikard
    ```

    Requires Ruby ≥ 3.3. Precompiled gems available; source builds require Rust.

=== "PHP"

    Requires PHP ≥ 8.3. Install the `spikard_php` extension with [PIE](https://github.com/php/pie):

    ```bash
    pie install goldziher/spikard
    ```

    The `Spikard\App` class is a PHP library in `packages/php`. Composer does not install it from Packagist, because
    the package there is the extension. Clone the repository at the release tag of your extension and add the
    directory as a path repository:

    ```bash
    git clone --depth 1 --branch <release-tag> https://github.com/Goldziher/spikard.git vendor-src/spikard
    composer config repositories.spikard path vendor-src/spikard/packages/php
    composer require goldziher/spikard:@dev
    ```

=== "Elixir"

    Add to your `mix.exs` dependencies:

    ```elixir
    {:spikard, "~> 0.18"}
    ```

    Requires Elixir ≥ 1.17, OTP ≥ 25. Precompiled NIFs available; source builds require Rust.

=== "Go"

    ```bash
    go get github.com/Goldziher/spikard
    ```

    Requires Go ≥ 1.27.

=== "Java"

    Add to `pom.xml`:

    ```xml
    <dependency>
        <groupId>dev.spikard</groupId>
        <artifactId>spikard</artifactId>
        <version>0.18.0</version>
    </dependency>
    ```

    Requires Java ≥ 25.

=== "C#"

    ```bash
    dotnet add package Spikard
    ```

    Requires .NET 10 or later.

=== "Kotlin"

    Add to `build.gradle.kts`:

    ```kotlin
    implementation("dev.spikard:spikard:0.18.0")
    ```

    Requires Kotlin ≥ 1.8.

=== "Dart"

    Add to `pubspec.yaml`:

    ```yaml
    dependencies:
      spikard: ^0.18.0
    ```

    Requires Dart ≥ 3.13.

=== "Swift"

    Add to `Package.swift`:

    ```swift
    .package(url: "https://github.com/Goldziher/spikard.git", from: "0.18.0")
    ```

    Requires Swift ≥ 6.2.

=== "Zig"

    Add to your `build.zig.zon`. `zig fetch` downloads the release and writes its URL and hash:

    ```bash
    zig fetch --save=spikard https://github.com/Goldziher/spikard/archive/v0.18.0.tar.gz
    ```

    Requires Zig 0.17 or later.

=== "C"

    Download the prebuilt C library and header from [GitHub Releases](https://github.com/Goldziher/spikard/releases):

    ```c
    #include "spikard.h"
    // Link against libspikard.so / libspikard.dylib / spikard.dll
    ```

=== "WebAssembly"

    ```bash
    pnpm add @spikard/node-wasm
    ```

    WASM provides client-side type stubs and serialization helpers for talking to a remote Spikard server. No server-side runtime.

=== "Rust"

    ```bash
    cargo add spikard
    ```

    Requires Rust ≥ 1.99.

## CLI

Install the CLI for code generation and schema validation:

```bash
cargo install spikard-cli
```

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
