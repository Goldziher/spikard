# Testing

The Rust crate ships an in-process test client for HTTP, WebSocket and SSE routes. In Python, TypeScript and Ruby,
`TestClient.from_app` (`TestClient.fromApp`) serves the application on a free local port of the test process, and
requests go through the same pipeline as any other. PHP and Elixir have no test client yet: start the application and
send it requests with any HTTP client.

The client has `get`, `head`, `options`, `post`, `put`, `patch`, `delete` and `request`, next to `websocket` and `sse`.
An error status is a response with an `application/problem+json` body, not an exception. An application can be served
once.

=== "Python"

    ```python
    with TestClient.from_app(app) as client:
        response = client.post("/items", json={"name": "pen"})
        assert response.status_code == 201
        assert response.json() == {"name": "pen"}
    ```

=== "TypeScript"

    ```typescript
    const client = await TestClient.fromApp(app);
    const response = await client.post("/items", { json: { name: "pen" } });
    expect(await response.json()).toEqual({ name: "pen" });
    await client.close();
    ```

=== "Ruby"

    ```ruby
    Spikard::TestClient.from_app(app) do |client|
      response = client.post('/items', json: { name: 'pen' })
      expect(response.json).to eq({ 'name' => 'pen' })
    end
    ```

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
