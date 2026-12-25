# Quick Start

Build the same minimal service in each binding. Choose a tab, copy the snippet, and run.

## Define routes

=== "Python"

    --8<-- "snippets/python/quickstart_routes.md"

=== "TypeScript"

    --8<-- "snippets/typescript/quickstart_routes.md"

=== "Ruby"

    --8<-- "snippets/ruby/quickstart_routes.md"

=== "PHP"

    Save as `app.php`, next to the `App.php` file from [Run it](#run-it):

    --8<-- "snippets/php/quickstart_routes.md"

=== "Rust"

    --8<-- "snippets/rust/quickstart_routes.md"

## Run it

=== "Python"

    ```bash
    pip install {{ package.python }}
    python app.py
    ```

    Then hit `http://localhost:8000/users/1`

=== "TypeScript"

    ```bash
    pnpm add {{ package.node }} zod
    pnpm add -D tsx
    pnpm tsx app.ts
    ```

    Then hit `http://localhost:8000/users/1`

=== "Ruby"

    ```bash
    gem install {{ package.ruby }} dry-struct
    ruby app.rb
    ```

    Then hit `http://localhost:8000/users/1`

=== "PHP"

    Install the `spikard_php` extension (see [Installation](installation.md)). The extension does not include the `App`
    class, and Composer does not autoload it. Copy
    [`packages/php/spikard/App.php`](https://github.com/Goldziher/spikard/blob/main/packages/php/spikard/App.php) from
    the repository, at the release tag of your extension, into the directory of `app.php`. Then run:

    ```bash
    php -d extension=spikard_php app.php
    ```

    Then hit `http://localhost:8000/users/1`

=== "Rust"

    ```bash
    cargo add {{ package.rust }} axum schemars serde_json
    cargo add serde --features derive
    cargo add tokio --features macros,rt-multi-thread
    cargo run
    ```

    inside your crate/binary, then hit `http://localhost:8000/users/1`

## Next steps

- Turn on [middleware](../guides/middleware.md), such as rate limits and auth, for a route.
- Wire JSON Schema validation so request/response contracts stay enforced.
- Deploy a Rust binary or a container image (see [Deployment](../guides/deployment.md)). The server listens on `127.0.0.1`
  and has no TLS, so read [Bind address](../guides/deployment.md#bind-address) and [TLS](../guides/deployment.md#tls) first.
