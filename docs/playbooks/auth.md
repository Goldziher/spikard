# Auth & Guards

Attach JWT or API key checks to a route, and let the Rust core reject the request.

## Token check middleware

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Tips

- Normalize header casing before checks (bindings expose lowercased headers).
- Short-circuit unauthorized requests with a structured body.
- Add per-route middleware for sensitive endpoints (admin, payments).
