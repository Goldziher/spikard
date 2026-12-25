# Configuration

Configure the server in code with `ServerConfig`.

!!! warning "Python, Ruby and PHP ignore the server configuration"
    `run()` in the Python, Ruby and PHP packages starts the server with default settings on
    `127.0.0.1:8000`. The `SPIKARD_SERVER_PORT` environment variable changes the port.
    Set [per-route options](middleware.md) in those languages.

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

- `host` / `port` – network binding for the HTTP server
- `request_timeout` / `shutdown_timeout` – tune timeouts for your workload
- `max_body_size` – prevent memory exhaustion from large uploads

## Middleware Defaults

- Request IDs and HTTP tracing are opt-in; enable via `enable_request_id` and `enable_http_trace` in ServerConfig
- Compression is configurable in ServerConfig or per route; CORS is configurable per route only

## Validation

A route validates requests when it has a schema. No setting turns validation on or off for the whole server, and
Spikard does not check HTTP responses against their schema. See [Validation Flows](validation.md).

## TLS and HTTP/2 (via Reverse Proxy)

Spikard listens on plain HTTP. Use a reverse proxy for TLS termination:

=== "nginx"

    ```nginx
    upstream spikard_backend {
        server 127.0.0.1:8080;
    }

    server {
        listen 443 ssl http2;
        server_name api.example.com;

        ssl_certificate /etc/ssl/certs/api.example.com.crt;
        ssl_certificate_key /etc/ssl/private/api.example.com.key;
        ssl_protocols TLSv1.2 TLSv1.3;
        ssl_ciphers HIGH:!aNULL:!MD5;

        location / {
            proxy_pass http://spikard_backend;
            proxy_set_header Host $host;
            proxy_set_header X-Real-IP $remote_addr;
            proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
            proxy_set_header X-Forwarded-Proto $scheme;
        }
    }
    ```

=== "Caddy"

    ```caddyfile
    api.example.com {
        reverse_proxy localhost:8080
    }
    ```

=== "Traefik"

    ```yaml
    # docker-compose.yml
    services:
      traefik:
        image: traefik:v3.7
        command:
          - --entrypoints.websecure.address=:443
          - --certificatesresolvers.myresolver.acme.tlschallenge=true
        ports:
          - "443:443"
        labels:
          - "traefik.http.routers.api.rule=Host(`api.example.com`)"
          - "traefik.http.routers.api.tls.certresolver=myresolver"
          - "traefik.http.services.api.loadbalancer.server.port=8080"
    ```

## Verify It Works

Start the server from the basic example, then call its route:

```bash
curl http://localhost:8080/health
# Expected: {"status":"ok"}
```

The examples on this page do not serve API docs or limit requests. `/docs`, `/redoc` and `/openapi.json` exist only when
`openapi` is set in ServerConfig with `enabled` set to `true`, and `429` responses need `rate_limit`.

Use the mise tasks (`mise run docs:serve`) to iterate on examples locally.
