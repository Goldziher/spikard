# Auth & Guards

Attach JWT or API key checks to a route, and let the Rust core reject the request.

## Token check middleware

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## API keys

- A route or a server reads the key from the header named by `header_name`; the default is `X-API-Key`. A key in the query string is ignored by default.
- For a client that cannot send a header, set `query_parameter` to the name of the parameter that carries the key. Access logs, proxy logs, browser history and traces record the URL, and the key with it, so set this only when you control every place that records URLs.
- A missing key and a wrong key both get the same 401 problem document. The server logs the reason at info level.
- The server does not start when API key authentication has no key, an empty key, an invalid header name or an empty query parameter name.

## Tips

- Normalize header casing before checks (bindings expose lowercased headers).
- Short-circuit unauthorized requests with a structured body.
- Add per-route middleware for sensitive endpoints (admin, payments).
