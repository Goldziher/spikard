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

## Answer with a problem

Spikard answers an unknown route with a `404` and an invalid body with a `400` or a `422` itself. When the route exists but the resource does not, or the operation is not allowed, the handler answers.

In Rust, fail with a `ProblemDetails`. In the other languages, return the document and set the status and the content type yourself; no binding has an exception class for problems yet. Add a `code` member when clients branch on your problem.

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

## Tips

- Use a registered `code` only with its own status, title and type. For your own kind of problem, set a `type` URI that you control and a `code` that is not in the list.
- Write `detail` for a person. Do not put exception text, a path or a query into it.
- Propagate request IDs in errors for tracing.
- Short-circuit auth/validation failures in middleware when possible.
