# HTTP Errors

Spikard describes an error with a problem document ([RFC 9457](https://www.rfc-editor.org/rfc/rfc9457.html)), which has the content type `application/problem+json`:

```json
{
  "type": "https://goldziher.github.io/spikard/errors/not-found",
  "title": "Resource Not Found",
  "status": 404,
  "detail": "No route matches the request",
  "code": "not_found"
}
```

| Member | Meaning |
| --- | --- |
| `type` | URI of the kind of problem. It is the address of the page that explains it. |
| `title` | Name of the kind of problem. |
| `status` | HTTP status of the response. |
| `detail` | Explanation of this occurrence. Show it to a person; do not parse it. |
| `code` | Identifier for programs. Branch on this member. |
| `errors` | One entry for each rejected value. Only a `validation_error` has it. |

A client must ignore members that it does not know. When Spikard answers with a `500`, the document does not say why the server failed: the cause is in the log of the server.

GraphQL and JSON-RPC calls report the errors of an operation in the format of their protocol. The `data` of a JSON-RPC error object is the problem document of the failure.

## Syntax or schema

Two codes cover a request that the server cannot use:

- `400` with `bad_request`: the body cannot be parsed, for example it is not valid JSON.
- `422` with `validation_error`: the body was parsed, but it or a parameter does not match the schema of the route.

A validation failure is never a `400`.

## Codes

A registered code always has the same status, title and type. Some codes are registered for checks that the server does not do yet, so the list is larger than what a server sends today.

<!-- BEGIN GENERATED PROBLEM CODES -->

| Code | Status | Meaning |
| --- | --- | --- |
| [`bad_request`](errors/bad-request.md) | 400 | The request is malformed, for example its body is not valid JSON. |
| [`content_length_mismatch`](errors/content-length-mismatch.md) | 400 | The `Content-Length` header does not match the size of the body. |
| [`multipart_filename_too_long`](errors/multipart-filename-too-long.md) | 400 | A file name in a multipart body is longer than the limit. |
| [`jsonrpc_invalid_request`](errors/jsonrpc-invalid-request.md) | 400 | The body is not a valid JSON-RPC 2.0 request. |
| [`unauthorized`](errors/unauthorized.md) | 401 | The credentials are missing or invalid. |
| [`forbidden`](errors/forbidden.md) | 403 | The caller is authenticated but not permitted to do this. |
| [`origin_not_allowed`](errors/origin-not-allowed.md) | 403 | The `Origin` header is not in the list of allowed origins. |
| [`not_found`](errors/not-found.md) | 404 | No route or resource matches the request. |
| [`jsonrpc_method_not_found`](errors/jsonrpc-method-not-found.md) | 404 | No JSON-RPC method has the requested name. |
| [`method_not_allowed`](errors/method-not-allowed.md) | 405 | The path exists but does not accept this HTTP method. |
| [`request_timeout`](errors/request-timeout.md) | 408 | The request was not received or answered within the time limit. |
| [`conflict`](errors/conflict.md) | 409 | The request conflicts with the current state of the resource. |
| [`payload_too_large`](errors/payload-too-large.md) | 413 | The body is larger than the limit. |
| [`multipart_too_many_parts`](errors/multipart-too-many-parts.md) | 413 | A multipart body has more parts than the limit. |
| [`multipart_part_too_large`](errors/multipart-part-too-large.md) | 413 | A file in a multipart body is larger than the limit. |
| [`multipart_field_too_large`](errors/multipart-field-too-large.md) | 413 | A text field in a multipart body is larger than the limit. |
| [`unsupported_media_type`](errors/unsupported-media-type.md) | 415 | The route does not accept the content type of the body. |
| [`unsupported_charset`](errors/unsupported-charset.md) | 415 | The character set of the body is not supported. |
| [`validation_error`](errors/validation-error.md) | 422 | The request is well formed but does not match its schema; `errors` lists each failure. |
| [`rate_limited`](errors/rate-limited.md) | 429 | Too many requests; the `Retry-After` header says when to try again. |
| [`headers_too_large`](errors/headers-too-large.md) | 431 | The request headers are larger than the limit. |
| [`internal_server_error`](errors/internal-server-error.md) | 500 | The server failed to process the request. |
| [`dependency_error`](errors/dependency-error.md) | 500 | A dependency of the route could not be resolved. |
| [`configuration_error`](errors/configuration-error.md) | 500 | The server configuration does not allow the request to be processed. |
| [`response_validation_failed`](errors/response-validation-failed.md) | 500 | The response of the handler does not match its schema. |
| [`service_unavailable`](errors/service-unavailable.md) | 503 | The server is not ready to process requests. |
| [`too_many_connections`](errors/too-many-connections.md) | 503 | The server has reached its limit of open connections. |
| [`gateway_timeout`](errors/gateway-timeout.md) | 504 | An upstream service did not answer in time; Spikard itself never sends this code. |

<!-- END GENERATED PROBLEM CODES -->

## Send a problem from a handler

A Rust handler fails with a `ProblemDetails`. A handler in Python, TypeScript or Ruby returns the document as a response and sets the status and the content type itself; there is no exception class for problems yet.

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

=== "Rust"

    ```rust
    use spikard::{App, HandlerError, ProblemDetails, RequestContext, get};

    #[tokio::main]
    async fn main() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();

        app.route(get("/orders/latest"), |_ctx: RequestContext| async {
            Err(HandlerError::from(ProblemDetails::not_found("There are no orders")))
        })?;

        app.run().await?;
        Ok(())
    }
    ```

An application can define its own kinds of problem: use a `type` URI that you control and a `code` that is not in the list. Do not reuse a registered `code` with another status.
