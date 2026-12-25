# Middleware

Middleware handles behavior that many routes share, such as auth, rate limits, and request IDs. In Python, Ruby and PHP, turn on the built-in middleware with [per-route options](../concepts/middleware.md#per-route-options). In Rust, you can also write your own.

## Add middleware

=== "Python"

    --8<-- "snippets/python/middleware_basic.md"

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    --8<-- "snippets/ruby/middleware_basic.md"

=== "PHP"

    --8<-- "snippets/php/middleware_basic.md"

=== "Rust"

    --8<-- "snippets/rust/middleware_basic.md"

## Patterns

### Auth guards

Set the JWT or API key option on a route, and the Rust core rejects requests that fail the check.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

### Observability

Set the request ID option on a route. See [Logging & Tracing](../playbooks/logging.md).

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

### Request shaping

Limit the request body, the time a request takes, or the request rate.

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Execution order

Spikard runs the per-route options in a fixed order, whatever order you write them in:

1. Request timeout
2. Request ID
3. API key authentication
4. JWT authentication
5. Authorization
6. Rate limit
7. CORS
8. Compression
9. Body limit
10. Handler

Rust lifecycle hooks of the same kind run in the order you register them.

## Testing middleware

Send requests to a running application, or to the Rust test client, and check the status and headers:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Tips

- Set auth options on every sensitive route. An option on one route does not protect another.
- In Rust, keep hooks short, and make slow I/O async.
