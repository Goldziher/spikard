# Installation

Spikard ships a Rust core plus 14 language bindings. Install only what you need; every binding shares the same runtime behavior.
[Platform support](../reference/platform-support.md) lists the prebuilt packages for each operating system, CPU and language version.

## Install by binding

=== "Python"

    ```bash
    pip install {{ package.python }}
    ```

    Requires Python ≥ {{ minimum.python }}. Wheels ship for CPython {{ runtimes.python }}.

=== "TypeScript / Node"

    ```bash
    pnpm add {{ package.node }}
    ```

    Requires Node ≥ {{ minimum.node }}. The package has prebuilt binaries.

=== "Ruby"

    ```bash
    gem install {{ package.ruby }}
    ```

    Requires Ruby ≥ {{ minimum.ruby }}. Precompiled gems available; source builds require Rust.

=== "PHP"

    ```bash
    composer require {{ package.php }}
    ```

    Requires PHP ≥ {{ minimum.php }}. For CI or non-interactive Composer runs:

    ```bash
    composer config allow-plugins.{{ package.php }} true
    composer require {{ package.php }}
    ```

=== "Elixir"

    Add to your `mix.exs` dependencies:

    ```elixir title="mix.exs"
    {:{{ package.elixir }}, "~> {{ version_minor }}"}
    ```

    Requires Elixir ≥ {{ minimum.elixir }}. Precompiled NIFs available; source builds require Rust.

=== "Go"

    ```bash
    go get {{ package.go }}
    ```

    Requires Go ≥ {{ minimum.go }}.

=== "Java"

    Add to `pom.xml`:

    ```xml
    <dependency>
        <groupId>dev.spikard</groupId>
        <artifactId>spikard</artifactId>
        <version>{{ version }}</version>
    </dependency>
    ```

    Requires Java ≥ {{ minimum.java }}.

=== "C#"

    ```bash
    dotnet add package {{ package.csharp }}
    ```

    Requires .NET ≥ {{ minimum.csharp }}.

=== "Kotlin"

    Add to `build.gradle.kts`:

    ```kotlin title="build.gradle.kts"
    implementation("{{ package.kotlin }}:{{ version }}")
    ```

    Built with Kotlin {{ minimum.kotlin }} for JVM {{ minimum.kotlin_jvm }}.

=== "Dart"

    Add to `pubspec.yaml`:

    ```yaml
    dependencies:
      {{ package.dart }}: ^{{ version }}
    ```

    Requires Dart ≥ {{ minimum.dart }}.

=== "Swift"

    Add to `Package.swift`:

    ```swift title="Package.swift"
    .package(url: "https://github.com/Goldziher/spikard.git", from: "{{ version }}")
    ```

    Requires Swift ≥ {{ minimum.swift }}. On macOS, it requires macOS {{ minimum.macos }} or later.

=== "Zig"

    Add to your `build.zig.zon`. `zig fetch` downloads the release and writes its URL and hash:

    ```bash
    zig fetch --save=spikard https://github.com/Goldziher/spikard/releases/download/v{{ version }}/spikard-zig-v{{ version }}.tar.gz
    ```

    Requires Zig ≥ {{ minimum.zig }}.

=== "C"

    Download the prebuilt C library and header from [GitHub Releases](https://github.com/Goldziher/spikard/releases):

    ```c
    #include "spikard.h"
    // Link against libspikard.so / libspikard.dylib / spikard.dll
    ```

=== "WebAssembly"

    ```bash
    pnpm add {{ package.wasm }}
    ```

    WASM provides client-side type stubs and serialization helpers for talking to a remote Spikard server. No server-side runtime.

=== "Rust"

    ```bash
    cargo add {{ package.rust }}
    ```

    Requires Rust ≥ {{ minimum.rust }}.

## Before you expose a service

The server listens on `127.0.0.1:8000` and serves plain HTTP. See [Deployment](../guides/deployment.md#bind-address) for
the bind address in containers, TLS and a security checklist.

## CLI

Install the CLI for code generation and schema validation:

```bash
cargo install {{ package.cli }}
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
