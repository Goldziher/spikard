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
| [`response_validation_failed`](errors/response-validation-failed.md) | 500 | The response of the handler does not match its schema. |
| [`service_unavailable`](errors/service-unavailable.md) | 503 | The server is not ready to process requests. |
| [`too_many_connections`](errors/too-many-connections.md) | 503 | The server has reached its limit of open connections. |
| [`gateway_timeout`](errors/gateway-timeout.md) | 504 | An upstream service did not answer in time; Spikard itself never sends this code. |

<!-- END GENERATED PROBLEM CODES -->

## Use the codes in your language

The Python, TypeScript and Ruby packages export every code of this list, so you do not type the strings by hand.

| Language | Code | Status and type URI |
| --- | --- | --- |
| Python | `ProblemCode.VALIDATION_ERROR`, a string enum | `ProblemCode.VALIDATION_ERROR.status` and `.type_uri` |
| TypeScript | `ProblemCode.ValidationError`, a constant object and a string union | `problemCodeDetails[code].status` and `.typeUri` |
| Ruby | `Spikard::ProblemCode::VALIDATION_ERROR` | `Spikard::ProblemCode::STATUS` and `TYPE_URI` |

=== "Python"

    --8<-- "snippets/python/validation/problem-codes.md"

=== "TypeScript"

    --8<-- "snippets/typescript/validation/problem-codes.md"

=== "Ruby"

    --8<-- "snippets/ruby/validation/problem-codes.md"

A later release can add codes, so keep a branch for a code that your program does not know.

## GraphQL errors

GraphQL is a preview in the Rust crates only. An error about a GraphQL document is not a problem document. It is an entry of `errors` in a GraphQL response with the HTTP status `200`, and its `extensions` can hold a `code`, a `status` and a `type`. These types exist only there:

<!-- BEGIN GENERATED GRAPHQL ERRORS -->

| Code | Meaning |
| --- | --- |
| [`GRAPHQL_PARSE_ERROR`](errors/graphql-parse-error.md) | The text of the GraphQL document is not valid GraphQL syntax. |
| [`JSON_ERROR`](errors/json-error.md) | A JSON value inside a GraphQL operation cannot be read. |
| [`GRAPHQL_VALIDATION_FAILED`](errors/graphql-validation-error.md) | The GraphQL document is not valid, for example because it is empty. |
| [`GRAPHQL_EXECUTION_ERROR`](errors/graphql-execution-error.md) | The GraphQL operation failed while it was executed. |
| [`GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED`](errors/complexity-limit-exceeded.md) | The GraphQL operation selects more than the complexity limit of the schema allows. No resolver ran. |
| [`GRAPHQL_DEPTH_LIMIT_EXCEEDED`](errors/depth-limit-exceeded.md) | The selections of the GraphQL operation are nested deeper than the depth limit of the schema allows. No resolver ran. |
| [`GRAPHQL_INTROSPECTION_DISABLED`](errors/introspection-disabled.md) | The GraphQL operation selects `__schema` or `__type`, and the schema has introspection turned off. |

<!-- END GENERATED GRAPHQL ERRORS -->

A `type` that is also in the list of problem codes has the same meaning, but `code` is in upper case and `status` is the HTTP status of the GraphQL response.

## Send a problem from a handler

A Rust handler fails with a `ProblemDetails`. In other languages a handler raises an exception with a status, an optional detail that the client receives, and optional extension members:

| Language | Exception |
|---|---|
| Python | `raise spikard.HTTPError(404, "no such item", extensions={"item_id": 7})` |
| TypeScript | `throw new HttpError(404, "no such item", { extensions: { itemId: 7 } })` |
| Ruby | `raise Spikard::HTTPError.new(404, "no such item", extensions: {item_id: 7})` |
| Go | `return nil, spikard.NewHTTPError(404, "no such item")` |
| C# | `throw new SpikardHttpException(404, "no such item")` |

The status gives the `code`, `title` and `type`; a status without a general code is `about:blank`. In PHP and Elixir a handler returns the document as a response and sets the status and the content type itself.

=== "Python"

    --8<-- "snippets/python/error-handling/app.md"

=== "TypeScript"

    --8<-- "snippets/typescript/error-handling/app.md"

=== "Ruby"

    --8<-- "snippets/ruby/error-handling/app.md"

=== "PHP"

    --8<-- "snippets/php/error-handling/app.md"

=== "Elixir"

    --8<-- "snippets/elixir/error-handling/app.md"

=== "Rust"

    --8<-- "snippets/rust/error-handling/app.md"

An application can define its own kinds of problem: use a `type` URI that you control and a `code` that is not in the list. Do not reuse a registered `code` with another status.
