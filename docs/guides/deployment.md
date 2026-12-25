# Deployment

Run a Rust application as a compiled binary, run a binding application with its language runtime, or package
either into a container. The `spikard` CLI has no command that serves an application.

## Local run options

=== "Rust"

    --8<-- "snippets/rust/run_app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/run_app.md"

=== "Python"

    --8<-- "snippets/python/run_app.md"

=== "Ruby"

    --8<-- "snippets/ruby/run_app.md"

=== "PHP"

    Install the extension and the package first, as [Installation](../getting-started/installation.md) shows. Up to and
    including 0.18, the published extension has no `app_run` function, so `run()` fails. Build the extension from the
    source.

    --8<-- "snippets/php/run_app.md"

## Production tips

- Read [Bind address](#bind-address), [TLS](#tls) and [Security checklist](#security-checklist) before you expose a
  service.
- Turn on request IDs with `enable_request_id`. In Rust, install a `tracing` subscriber to see the span of each request.
- Set `health` in `ServerConfig` and point the probes of your orchestrator at `/livez` and `/readyz`. See
  [Server settings](configuration.md#server-settings).
- Spikard is experimental and pre-1.0, and it is not yet recommended for production. See the
  [roadmap](../roadmap.md).

## Bind address

Spikard listens on `127.0.0.1:8000` by default, in every binding that has a server. Only programs on the same machine
can reach that address. In a container, `127.0.0.1` is the container itself, so a published port cannot reach the
service until it listens on `0.0.0.0`.

Set the address in `ServerConfig`. This Rust program keeps the safe default and lets the environment change it:

--8<-- "snippets/rust/config_environment.md"

- `host` must be an IP address, such as `127.0.0.1`, `0.0.0.0` or `[::]`. A name such as `localhost` fails at startup.
- `SPIKARD_HOST` and `SPIKARD_PORT` are names from this example. Spikard does not read them itself.
- `0.0.0.0` means every network interface. Use it only where something else limits who can connect: a private container
  network, a firewall or a reverse proxy.

The bindings take the address from their `ServerConfig` too. Only the low-level Python class `spikard.service.App` ignores
it; use `spikard.App`. Up to and including 0.18, `run()` in Python, Ruby and Elixir ignores `ServerConfig` and always
listens on `127.0.0.1`.

### Container image

This image runs the program above. The image sets the address explicitly, so the program keeps `127.0.0.1` everywhere
else:

```dockerfile
FROM rust:1.99.1-slim-trixie AS build
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:trixie-slim
COPY --from=build /app/target/release/your_app /usr/local/bin/your_app
ENV SPIKARD_HOST=0.0.0.0
ENV SPIKARD_PORT=8080
EXPOSE 8080
USER nobody
CMD ["your_app"]
```

Replace `your_app` with the name of your binary. The build needs Rust 1.99 or later, so any `rust` image from that
version on works. To try the image without exposing it to your network, publish the port on the loopback address of the
host:

```bash
docker build -t your-app .
docker run --rm -p 127.0.0.1:8080:8080 your-app
```

## TLS

Spikard serves plain HTTP. `ServerConfig` has no TLS option, and version 1.0 will not add one
([ADR 0030](../adr/0030-ship-secure-defaults-and-reject-unsafe-configuration.md)). A reverse proxy or a load balancer
terminates TLS and forwards plain HTTP to Spikard. Make sure that clients can reach only the proxy.

=== "Caddy and containers"

    Only the proxy publishes ports. The application listens on `0.0.0.0` inside the private Compose network.

    ```yaml
    # compose.yaml
    services:
      app:
        build: .
        environment:
          SPIKARD_HOST: 0.0.0.0
          SPIKARD_PORT: "8080"

      proxy:
        image: caddy:2
        ports:
          - "80:80"
          - "443:443"
        volumes:
          - ./Caddyfile:/etc/caddy/Caddyfile:ro
          - caddy_data:/data

    volumes:
      caddy_data:
    ```

    Caddy gets and renews the certificate for the name in the `Caddyfile`:

    ```caddyfile
    api.example.com {
        reverse_proxy app:8080
    }
    ```

=== "nginx on the same host"

    The application keeps the default `127.0.0.1` address, so other machines can reach it only through nginx.

    ```nginx
    server {
        listen 443 ssl;
        server_name api.example.com;

        ssl_certificate /etc/ssl/certs/api.example.com.crt;
        ssl_certificate_key /etc/ssl/private/api.example.com.key;
        ssl_protocols TLSv1.2 TLSv1.3;

        location / {
            proxy_pass http://127.0.0.1:8000;
            proxy_http_version 1.1;
            proxy_set_header Host $host;
            proxy_set_header X-Forwarded-For $remote_addr;
            proxy_set_header X-Forwarded-Proto $scheme;
        }
    }
    ```

### Forwarding headers

By default, Spikard ignores `X-Forwarded-For`. It never reads `X-Forwarded-Proto`, `X-Real-IP` or `Forwarded`.

- Behind a proxy, the client address that Spikard sees is the address of the proxy. An address-based rate limit then
  counts all clients together. List the proxy in `trusted_proxies`, and the rate limit reads the client address from
  `X-Forwarded-For`. See [Rate limits](configuration.md#rate-limits).
- A handler can still read these headers. Trust them only when the proxy overwrites what the client sent, as the nginx
  example does, and when no client can go around the proxy.

## Security checklist

The table shows the defaults of this version. The
[configuration reference](../reference/configuration.md#serverconfig) describes every field.

| Control | Default | Field |
| --- | --- | --- |
| Bind address | `127.0.0.1` | [`host`](../reference/configuration.md#serverconfig) |
| TLS | None; use a proxy | None |
| Trusted proxies | None, so `X-Forwarded-For` is ignored | [`trusted_proxies`](../reference/configuration.md#serverconfig) |
| Request body limit | 1 MiB, also after decompression | [`max_body_size`](../reference/configuration.md#serverconfig) |
| Request timeout | 10 s for the request headers, 30 s to the response headers | [`header_read_timeout_ms`, `response_headers_timeout_ms`](../reference/configuration.md#serverconfig) |
| Stream idle timeout | 60 s without an event, a chunk or a message | [`stream_idle_timeout_ms`](../reference/configuration.md#serverconfig) |
| Rate limit | Off. When you set it: 100 requests per 1000 ms for each client address | [`rate_limit`](../reference/configuration.md#ratelimitconfig) |
| API key location | The `X-API-Key` header, never the query string | [`header_name`, `query_parameter`](../reference/configuration.md#apikeyconfig) |
| CORS | Off | [`cors` on a route](../reference/configuration.md#corsconfig) |
| API documentation pages | Off | [`openapi`](../reference/configuration.md#openapiconfig) |
| `X-Content-Type-Options: nosniff` | On every response | None |
| Other security headers | Off | [`security_headers`](../reference/configuration.md#serverconfig) |

Before you expose a service:

- [ ] TLS ends at a proxy or load balancer, and clients cannot reach the Spikard port directly.
- [ ] `header_read_timeout_ms` and `response_headers_timeout_ms` are not `0`, and the proxy has limits of its own.
- [ ] `max_body_size` is no larger than your largest valid request.
- [ ] The proxy or `rate_limit` sets per-client limits. With `rate_limit` behind a proxy, `trusted_proxies` lists that
      proxy.
- [ ] Clients send API keys in the header. `query_parameter` of the API key settings is not set, because proxies can log
      the query string.
- [ ] Secrets come from the environment or a secret store, not from the source code or the image.
- [ ] The process does not run as root.
- [ ] You use a [supported version](https://github.com/Goldziher/spikard/blob/main/SECURITY.md#supported-versions).

Report a vulnerability through the
[security policy](https://github.com/Goldziher/spikard/blob/main/SECURITY.md#reporting-a-vulnerability), not in a public
issue.
