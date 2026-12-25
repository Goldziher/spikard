# Error Handling

Answer every failure with a problem document ([RFC 9457](https://www.rfc-editor.org/rfc/rfc9457.html)), so a client handles your errors and the errors of Spikard in the same way. A client branches on `code`; [HTTP Errors](../errors.md) lists the codes that Spikard uses.

## What a client receives

This is the body of a `404`. Its content type is `application/problem+json`.

```json
{
  "type": "https://goldziher.github.io/spikard/errors/not-found",
  "title": "Resource Not Found",
  "status": 404,
  "detail": "No order has the ID 42",
  "code": "not_found"
}
```

## Answer 400

In Rust, fail with a `ProblemDetails`. In the other languages, return the document and set the status and the content type yourself; no binding has an exception class for problems yet.

=== "Python"

    ```python
    import json

    from spikard import App, Response

    app = App()


    @app.get("/fail")
    async def fail() -> Response:
        problem = {
            "type": "https://goldziher.github.io/spikard/errors/bad-request",
            "title": "Bad Request",
            "status": 400,
            "detail": "The export format is not supported",
            "code": "bad_request",
        }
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
      return {
        statusCode: 400,
        headers: { "content-type": "application/problem+json" },
        content: {
          type: "https://goldziher.github.io/spikard/errors/bad-request",
          title: "Bad Request",
          status: 400,
          detail: "The export format is not supported",
          code: "bad_request",
        },
      };
    });
    ```

=== "Ruby"

    ```ruby
    require "spikard"

    app = Spikard::App.new

    app.get("/fail") do
      {
        status_code: 400,
        headers: { "content-type" => "application/problem+json" },
        content: {
          type: "https://goldziher.github.io/spikard/errors/bad-request",
          title: "Bad Request",
          status: 400,
          detail: "The export format is not supported",
          code: "bad_request"
        }
      }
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
        'headers' => ['content-type' => 'application/problem+json'],
        'content' => [
            'type' => 'https://goldziher.github.io/spikard/errors/bad-request',
            'title' => 'Bad Request',
            'status' => 400,
            'detail' => 'The export format is not supported',
            'code' => 'bad_request',
        ],
    ]);
    ```

=== "Rust"

    ```rust
    use spikard::{App, HandlerError, ProblemDetails, RequestContext, get};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();

        app.route(get("/fail"), |_ctx: RequestContext| async {
            Err(HandlerError::from(ProblemDetails::bad_request(
                "The export format is not supported",
            )))
        })?;

        app.run().await?;
        Ok(())
    }
    ```

## Answer 404

Spikard answers an unknown route with a `404` itself. When the route exists but the resource does not, the handler answers.

=== "Python"

    ```python
    import json

    from spikard import App, Response

    app = App()


    @app.get("/orders/{order_id}")
    async def get_order(order_id: str) -> Response:
        problem = {
            "type": "https://goldziher.github.io/spikard/errors/not-found",
            "title": "Resource Not Found",
            "status": 404,
            "detail": f"No order has the ID {order_id}",
            "code": "not_found",
        }
        return Response(
            content=json.dumps(problem),
            status_code=404,
            headers={"content-type": "application/problem+json"},
        )
    ```

=== "TypeScript"

    ```typescript
    import { App } from "@spikard/node";

    const app = new App();

    app.get("/orders/latest", {}, async () => {
      return {
        statusCode: 404,
        headers: { "content-type": "application/problem+json" },
        content: {
          type: "https://goldziher.github.io/spikard/errors/not-found",
          title: "Resource Not Found",
          status: 404,
          detail: "There are no orders",
          code: "not_found",
        },
      };
    });
    ```

=== "Ruby"

    ```ruby
    require "spikard"

    app = Spikard::App.new

    app.get("/orders/latest") do
      {
        status_code: 404,
        headers: { "content-type" => "application/problem+json" },
        content: {
          type: "https://goldziher.github.io/spikard/errors/not-found",
          title: "Resource Not Found",
          status: 404,
          detail: "There are no orders",
          code: "not_found"
        }
      }
    end
    ```

## Tips

- Use a registered `code` only with its own status, title and type. For your own kind of problem, set a `type` URI that you control and a `code` that is not in the list.
- Write `detail` for a person. Do not put exception text, a path or a query into it.
- Propagate request IDs in errors for tracing.
- Short-circuit auth/validation failures in middleware when possible.
