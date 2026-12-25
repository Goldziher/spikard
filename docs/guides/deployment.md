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

    Copy `App.php` next to your program first, as the [quick start](../getting-started/quickstart.md#run-it) shows.

    --8<-- "snippets/php/run_app.md"

## Production tips

- Set explicit `host`/`port` and timeouts; avoid relying on defaults in container platforms.
- Enable structured logging + tracing (OTel recommended) and forward request IDs.
- Run health checks against a lightweight endpoint with minimal middleware.
- Use the mise tasks to build bindings before containerizing (`mise run build` or targeted language tasks).

## Versioned docs & config

- Publish docs with `mise run docs:deploy` after syncing schemas/code.
- Keep configuration declarative and environment-driven (see [Configuration](configuration.md)).

## Example Dockerfile sketch

```dockerfile
FROM rust:1.99.1-slim-trixie AS build
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:trixie-slim
WORKDIR /app
COPY --from=build /app/target/release/your_app /usr/local/bin/your_app
ENV HOST=0.0.0.0
ENV PORT=8080
CMD ["your_app"]
```

Replace `your_app` with your binary name. Configure host and port via environment variables in your ServerConfig.
