# Quick Start

Build the same minimal service in each binding. Choose a tab, copy the program, and run it. [Examples](../guides/examples.md)
has longer programs, also for Elixir, Go, Java and C#.

## Define a route

=== "Python"

    --8<-- "snippets/python/hello-world/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/hello-world/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/hello-world/app.md"

=== "PHP"

    !!! warning "This program does not run yet"
        The package has no class `Spikard\App`: `App` is global and Composer does not load it. Use the PHP program in
        [Deployment](../guides/deployment.md#local-run-options) instead.

    --8<-- "snippets/php/hello-world/app.md"

=== "Rust"

    --8<-- "snippets/rust/hello-world/app.md"

## Run it

=== "Python"

    ```bash
    pip install {{ package.python }}
    python app.py
    ```

=== "TypeScript"

    Save the program as `app.mts`. Node.js 22.18 and later run TypeScript without a build step.

    ```bash
    pnpm add {{ package.node }}
    node app.mts
    ```

=== "Ruby"

    ```bash
    gem install {{ package.ruby }}
    ruby app.rb
    ```

=== "PHP"

    Install the PHP package and build the `spikard_php` extension from the source (see [Installation](installation.md)):
    in the published extension up to and including 0.18, `run()` fails. Save the PHP program in
    [Deployment](../guides/deployment.md#local-run-options) as `public/app.php`, because it loads
    `../vendor/autoload.php`. Then run:

    ```bash
    php -d extension=spikard_php public/app.php
    ```

=== "Rust"

    ```bash
    cargo add {{ package.rust }} axum serde_json
    cargo add tokio --features macros,rt-multi-thread
    cargo run
    ```

Then send a request from another terminal:

```bash
curl http://127.0.0.1:8000/hello/Ada
```

```json
{ "message": "Hello, Ada!" }
```

The PHP program in Deployment has the fixed path `/health`, because a handler registered with `get` receives no request
([#231](https://github.com/Goldziher/spikard/issues/231)):

```bash
curl http://127.0.0.1:8000/health
```

```json
{ "status": "ok" }
```

## Next steps

- Turn on [middleware](../guides/middleware.md), such as rate limits and auth, for a route.
- Wire JSON Schema validation so request/response contracts stay enforced.
- Deploy a Rust binary or a container image (see [Deployment](../guides/deployment.md)). The server listens on `127.0.0.1`
  and has no TLS, so read [Bind address](../guides/deployment.md#bind-address) and [TLS](../guides/deployment.md#tls) first.
