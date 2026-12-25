# Error Handling

Standardize errors so clients can rely on status codes and payload shape.

## Return an error status

A handler sets the status itself. This example answers `400` with an RFC 9457 style body.

=== "Python"

    ```python
    import json

    from spikard import App, Response

    app = App()


    @app.get("/fail")
    async def fail() -> Response:
        problem = {"title": "Bad request", "status": 400}
        return Response(
            content=json.dumps(problem),
            status_code=400,
            headers={"content-type": "application/problem+json"},
        )
    ```

=== "TypeScript"

    ```typescript
    import { App } from "@spikard/node";

    const app = new App();

    app.get("/fail", {}, async () => {
      return { statusCode: 400, content: { title: "Bad request", status: 400 } };
    });
    ```

=== "Ruby"

    ```ruby
    require "spikard"

    app = Spikard::App.new

    app.get("/fail") do
      { status_code: 400, content: { title: "Bad request", status: 400 }, headers: {} }
    end
    ```

=== "PHP"

    ```php
    <?php

    declare(strict_types=1);

    require __DIR__ . '/vendor/autoload.php';

    use Spikard\App;

    $app = new App();

    $app->get('/fail', fn (): array => [
        'status_code' => 400,
        'content' => ['title' => 'Bad request', 'status' => 400],
        'headers' => ['content-type' => 'application/problem+json'],
    ]);
    ```

=== "Rust"

    ```rust
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Json};
    use serde_json::json;
    use spikard::{App, RequestContext, get};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();

        app.route(get("/fail"), |_ctx: RequestContext| async {
            let problem = json!({ "title": "Bad request", "status": 400 });
            Ok((StatusCode::BAD_REQUEST, Json(problem)).into_response())
        })?;

        app.run().await?;
        Ok(())
    }
    ```

## Tips

- Prefer structured bodies (RFC 9457 style) with `type`, `title`, `detail`, `status` fields.
- Propagate request IDs in errors for tracing.
- Short-circuit auth/validation failures in middleware when possible.
