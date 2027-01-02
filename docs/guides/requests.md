# Requests & Responses

Each binding passes request data to a handler in its own way: typed arguments in Python, keyword arguments in
Ruby, a request object in TypeScript, and a context object in Rust. A PHP handler receives the request body
only.

## Read request data

=== "Python"

    --8<-- "snippets/python/request_data.md"

=== "TypeScript"

    --8<-- "snippets/typescript/request_data.md"

=== "Ruby"

    --8<-- "snippets/ruby/request_data.md"

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    `request_body`, `response_body` and `params` take a type that implements `spikard::Schema`. `spikard::impl_schema!`
    implements it for a type that derives `schemars::JsonSchema`.

    --8<-- "snippets/rust/request_data.md"

## Return responses

=== "Python"

    --8<-- "snippets/python/response_basic.md"

=== "TypeScript"

    --8<-- "snippets/typescript/response_basic.md"

=== "Ruby"

    --8<-- "snippets/ruby/response_basic.md"

=== "PHP"

    --8<-- "snippets/php/response_basic.md"

=== "Rust"

    --8<-- "snippets/rust/response_basic.md"

## Tips

- Use DTOs/schemas so validation runs before your handler executes.
- Prefer returning plain values/structs; the runtime will serialize and set content types.
- For streaming/WebSocket/SSE, see the streaming section in the concepts docs.
