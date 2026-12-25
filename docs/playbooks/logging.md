# Logging & Tracing

Request IDs are off by default. The server opens a `tracing` span for every request; see
[Request spans](../guides/configuration.md#request-spans).

## Add request IDs

Set the option on a route in Python, Ruby and PHP. In Rust, `ServerConfig` turns request IDs
on for the whole server.

=== "Python"

    ```python
    from spikard import App

    app = App()


    @app.get("/", middleware={"request_id": True})
    async def index() -> dict:
        return {"status": "ok"}
    ```

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    ```ruby
    require "spikard"

    app = Spikard::App.new

    app.get("/", middleware: { request_id: true }) do
      { status: "ok" }
    end
    ```

=== "PHP"

    ```php
    <?php

    declare(strict_types=1);

    require __DIR__ . '/vendor/autoload.php';

    use Spikard\App;

    $app = new App();

    $app->get('/', fn (): array => ['status' => 'ok'], ['requestId' => true]);
    ```

=== "Rust"

    ```rust
    use serde_json::json;
    use spikard::{App, HttpResponse, RequestContext, ServerConfig, get};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        let config = ServerConfig::builder()
            .enable_request_id(true)
            .build()?;

        let mut app = App::new().config(config);

        app.route(get("/"), |ctx: RequestContext| async move {
            Ok(HttpResponse::json(json!({ "request_id": ctx.header("x-request-id") })))
        })?;

        app.run().await?;
        Ok(())
    }
    ```

## Tips

- Responses carry the request ID in the `x-request-id` header.
- When request IDs are off, a response to a failure of the server still has an `x-request-id`. Search the log for it to
  find the cause.
- A client can send its own ID of 1 to 128 letters, digits, `.`, `_` or `-`. Any other value is replaced by a new UUID.
- Put the request ID in error bodies and log lines, so that one ID finds both.
