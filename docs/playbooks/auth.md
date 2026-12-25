# Auth & Guards

Attach JWT or API key checks to a route, and let the Rust core reject the request.

## Token checks

See [Authenticate a request](../guides/examples.md#authenticate-a-request) for programs with a JWT, a role and an API key.

## Tips

- Normalize header casing before checks (bindings expose lowercased headers).
- Short-circuit unauthorized requests with a structured body.
- Add per-route middleware for sensitive endpoints (admin, payments).
