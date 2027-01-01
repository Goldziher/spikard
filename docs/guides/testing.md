# Testing

The Rust crate ships an in-process test client for HTTP, WebSocket and SSE routes. The `TestClient` that
Python and TypeScript export cannot be created from an `App`, and the PHP and Ruby `App` classes have no in-process
HTTP client. In those languages, start the application and send it requests with any HTTP client.

## Enable the test client in Rust

The Rust test client is behind the Cargo feature `testing`, which is off by default, so that a server does not build a
test framework. Enable it for your tests:

```toml
[dev-dependencies]
spikard = { version = "{{ version }}", features = ["testing"] }
```

The feature adds the module `spikard::testing` and the types `TestClient`, `ResponseSnapshot`, `SnapshotError`,
`WebSocketConnection`, `WebSocketMessage` and `GraphQLSubscriptionSnapshot`. With `spikard-http` alone, enable its
feature of the same name.

## Quick Start

=== "Python"

    Example pending: see [#386](https://github.com/Goldziher/spikard/issues/386).

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    Example pending: see [#388](https://github.com/Goldziher/spikard/issues/388).

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    --8<-- "snippets/rust/test_quickstart.md"

## Unit Testing Handlers

Test individual handlers with different inputs:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Testing Validation

Test request and response validation with invalid inputs:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Testing Middleware

Test middleware behavior and execution order:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Testing WebSocket

Test WebSocket connections and message exchange:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Testing Server-Sent Events (SSE)

Test SSE streams:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Integration Testing

Test multiple endpoints together:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Best Practices

1. **Test error cases** - don't just test happy paths
2. **Test validation** - ensure invalid inputs are rejected
3. **Test middleware** - verify auth, logging, etc. work correctly
4. **Use fixtures** - reuse common test setups
5. **Test streaming** - verify WebSocket and SSE endpoints work correctly

## Verify It Works

Run your tests:

=== "Python"

    --8<-- "snippets/python/test_run.md"

=== "TypeScript"

    --8<-- "snippets/typescript/test_run.md"

=== "Ruby"

    --8<-- "snippets/ruby/test_run.md"

=== "PHP"

    --8<-- "snippets/php/test_run.md"

=== "Rust"

    --8<-- "snippets/rust/test_run.md"

## Next Steps

- See the [Validation Guide](validation.md) for testing validation schemas
- See the [Middleware Guide](middleware.md) for testing middleware chains
- See the [Streaming Guide](../playbooks/streaming.md) for advanced SSE/WebSocket testing
