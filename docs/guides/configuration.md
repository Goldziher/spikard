# Configuration

Configure the server in code with `ServerConfig`.

!!! warning "Some options have no effect yet"
    `shutdown_timeout` and `grpc` are accepted but not used. `run()` does not apply `workers` either: only
    `spikard_http::build_server_runtime` reads it, when you build the Tokio runtime yourself. PHP serves one request at a
    time and rejects `workers` above 1.

## Basic ServerConfig

Create and configure your server with explicit settings:

=== "Python"

    Example pending: see [#386](https://github.com/Goldziher/spikard/issues/386).

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    Example pending: see [#388](https://github.com/Goldziher/spikard/issues/388).

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    --8<-- "snippets/rust/config_server.md"

## Environment Variable Overrides

Spikard reads one setting from the environment: `SPIKARD_SERVER_PORT` overrides the configured port. Read any other
setting yourself:

=== "Python"

    Example pending: see [#386](https://github.com/Goldziher/spikard/issues/386).

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    Example pending: see [#388](https://github.com/Goldziher/spikard/issues/388).

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    --8<-- "snippets/rust/config_environment.md"

Run with: `SPIKARD_PORT=8080 cargo run`

## Production Configuration

Full production setup with compression, rate limiting, and monitoring:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Server Settings

- `host` / `port` – network binding for the HTTP server. `host` must be an IP address: with `localhost` the server
  does not start.
- `request_timeout` – stop requests that take too long
- `max_body_size` – prevent memory exhaustion from large uploads

## Middleware Defaults

- Request IDs and HTTP tracing are opt-in; enable via `enable_request_id` and `enable_http_trace` in ServerConfig
- Compression is configurable in ServerConfig or per route; CORS is configurable per route only

## Validation

A route validates requests when it has a schema. No setting turns validation on or off for the whole server, and
Spikard does not check HTTP responses against their schema. See [Validation Flows](validation.md).

## TLS and HTTP/2 (via Reverse Proxy)

Spikard serves plain HTTP and has no TLS option. A reverse proxy or a load balancer terminates TLS. See
[TLS](deployment.md#tls) for proxy examples and [Bind address](deployment.md#bind-address) for containers.

## Verify It Works

Start the server from the basic example, then call its route:

```bash
curl http://localhost:8080/health
# Expected: {"status":"ok"}
```

The examples on this page do not serve API docs or limit requests. `/docs`, `/redoc` and `/openapi.json` exist only when
`openapi` is set in ServerConfig with `enabled` set to `true`, and `429` responses need `rate_limit`.
