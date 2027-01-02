# Configuration

Configure the server in code with `ServerConfig`.

!!! warning "One option has no effect yet"
    `run()` does not apply `workers`: only `spikard_http::build_server_runtime` reads it, when you build the Tokio runtime
    yourself. PHP serves one request at a time and rejects `workers` above 1.

## Basic ServerConfig

Create and configure your server with explicit settings:

=== "Python"

    Example pending: see [#386](https://github.com/Goldziher/spikard/issues/386).

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    Example pending: see [#388](https://github.com/Goldziher/spikard/issues/388).

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    --8<-- "snippets/rust/config_server.md"

## Environment Variable Overrides

Spikard reads no setting from the environment. Read it yourself:

=== "Python"

    Example pending: see [#386](https://github.com/Goldziher/spikard/issues/386).

=== "TypeScript"

    Example pending: see [#387](https://github.com/Goldziher/spikard/issues/387).

=== "Ruby"

    Example pending: see [#388](https://github.com/Goldziher/spikard/issues/388).

=== "PHP"

    Example pending: see [#389](https://github.com/Goldziher/spikard/issues/389).

=== "Rust"

    --8<-- "snippets/rust/config_environment.md"

Run with: `SPIKARD_PORT=8080 cargo run`

## Production Configuration

Full production setup with compression, rate limiting, and monitoring:

Example pending: Python ([#386](https://github.com/Goldziher/spikard/issues/386)), TypeScript ([#387](https://github.com/Goldziher/spikard/issues/387)), Ruby ([#388](https://github.com/Goldziher/spikard/issues/388)), PHP ([#389](https://github.com/Goldziher/spikard/issues/389)), Rust ([#391](https://github.com/Goldziher/spikard/issues/391)).

## Server Settings

- `host` / `port` – network binding for the HTTP server. `host` must be an IP address: with `localhost` the server
  does not start. With port `0` the system chooses a free port; in Rust, the handle of `App::start` has it
- `max_body_size` – limit for a request body in bytes. A larger one answers 413. A route can have its own limit, and `0`
  turns it off there too
- `header_read_timeout_ms` – how long a client may take to send the headers of a request. Then the connection closes
- `response_headers_timeout_ms` – how long a request may take until its response starts. Then it answers 408
- `stream_idle_timeout_ms` – how long a response stream, an SSE stream or a WebSocket connection may stay silent. Then
  it closes. Keep-alive comments, pings and pongs do not count. A connection also closes when the client takes no data of
  a response for that long
- `max_connections` – how many connections may be open at the same time, 20,000 by default. A further client is not
  refused: the server does not accept its connection until another one closes, so it waits in the backlog of the
  operating system. A WebSocket or SSE connection counts for as long as it is open. `0` turns the limit off. The limit of
  the process on open files, which `ulimit -n` shows, applies too and is often lower
- `shutdown_timeout_ms` – how long a stop waits for open requests and background tasks. Then it aborts them. See
  [Stopping a server](../concepts/runtime.md#stopping-a-server)
- `stop_accept_window_ms` – how long the server accepts connections after it was told to stop. Use it behind a load
  balancer that takes time to notice
- `health` – a liveness and a readiness endpoint, which need no credentials (default: none). `liveness_path` (`/livez`)
  answers 200 while the server runs. `readiness_path` (`/readyz`) answers 503 after the server was told to stop, and when
  a readiness check fails or takes longer than `check_timeout_ms` (2,000; `0` turns the limit off). In Rust,
  `App::readiness_check` registers a check. The rate limit of the server counts the probes too
- `handle_signals` – whether SIGINT and SIGTERM stop the server (default: on). A second signal aborts the open requests.
  A server started with `App::start` in Rust ignores this setting: stop it with its handle
- `expose_error_details` – whether a 5xx answer says what failed (default: off). Turn it on only for development
- `response_validation` – what happens to a JSON response that does not match the response schema of its route: `Off`
  (default), `Log` or `Enforce`. See [Response validation](../concepts/validation.md#response-validation)

A limit that you do not set has its default, and `0` turns it off:

| Limit | Default |
| --- | --- |
| `max_body_size` | 1 MiB |
| `header_read_timeout_ms` | 10,000 |
| `response_headers_timeout_ms` | 30,000 |
| `stream_idle_timeout_ms` | 60,000 |
| `shutdown_timeout_ms` | 30,000 |
| `max_connections` | 20,000 |
| `stop_accept_window_ms` | 0, or 1,000 with `health` |

`ServerConfig::development()` has larger limits, sends the cause of a failure to the client and logs a warning at startup.
It does not turn GraphQL introspection on: use [`SchemaConfig::development()`](graphql.md) for the schema as well.

- `multipart` – limits for `multipart/form-data` bodies. A limit that you do not set has its default; `0` turns it
  off. In Rust, a route can override each limit with `RouteBuilder::multipart`.

| Limit | Default | Answer when exceeded |
| --- | --- | --- |
| `max_parts` | 100 parts | 413 |
| `max_part_size` | 10 MiB for each file | 413 |
| `max_field_size` | 1 MiB for each text field | 413 |
| `max_filename_length` | 255 bytes | 400 |

The whole multipart body must also fit in `max_body_size`, or in the body limit of the route; a larger one answers
413. To accept a file of more than 1 MiB, raise that limit.

Spikard parses a body as multipart only when its `Content-Type` is `multipart/form-data`.

- `websocket` and `sse` – settings of the WebSocket and the SSE routes, which are a Rust API. Each limit counts for one
  route. A route with settings of its own uses none of these.

| Setting of `websocket` | Default | `0` |
| --- | --- | --- |
| `max_frame_size` | 64 KiB; a larger frame closes the connection with code 1009 | no limit |
| `max_message_size` | 1 MiB; a larger message closes the connection with code 1009 | no limit |
| `send_buffer` | 64 messages that wait for a slow client | not valid |
| `ping_interval_ms` | 30,000 | no pings |
| `max_connections` | 10,000; one more answers 503 | no limit |
| `allowed_origins` | the origins that the CORS policy of the route lists, else the same origin | |
| `subprotocols` | none | |

A browser does not apply CORS to a WebSocket handshake, so the server checks the `Origin` header itself. With
`allowed_origins` set, only the listed origins connect, and `"*"` accepts every page. Without it:

| CORS policy of the route | A handshake of a page is accepted from |
| --- | --- |
| Lists origins | the listed origins. List the origin of the server too, if its pages connect |
| Has `*` | the origin of the server only |
| None | the origin of the server only |

A wildcard CORS policy does not open the socket. To accept every page, set `allowed_origins: ["*"]` in `websocket` or on
the route. A handshake without an `Origin` header, which no browser sends, is always accepted. A refused one answers 403
`origin_not_allowed`.

| Setting of `sse` | Default | `0` |
| --- | --- | --- |
| `keep_alive_ms` | 15,000 | no comments |
| `keep_alive_text` | `keep-alive`, without a line break | |
| `buffer` | 16 events that wait for a slow client | not valid |
| `max_connections` | 10,000; one more answers 503 | no limit |

Pings and keep-alive comments do not reset `stream_idle_timeout_ms`.

## Middleware Defaults

- Request IDs are opt-in; enable them with `enable_request_id` in ServerConfig
- With request IDs on, a client can send its own `x-request-id` of 1 to 128 letters, digits, `.`, `_` or `-`. Any other
  value is replaced by a generated UUID
- With request IDs off, only the response to a failure of the server has an `x-request-id`. The ID is new, and the log
  has the cause of the failure under it
- Every response has `X-Content-Type-Options: nosniff`. In Rust, `ServerConfig::security_headers` also sets
  `Strict-Transport-Security`, `X-Frame-Options`, `Referrer-Policy` and the `frame-ancestors` directive; all four are off
  by default. A route that you merge into the router that `App::into_router()` returns gets them only when
  `Server::run_with_config` serves that router; `App::merge_axum_router` adds it with the headers
- Compression is configurable in ServerConfig or per route; CORS is configurable per route only. The server does
  not start with a policy that allows the origin `*` together with credentials; list the origins instead
- The settings of ServerConfig apply to every route: also to static files, `/docs`, `/redoc`, `/openapi.json`,
  `/asyncapi.json`, `/rpc`, WebSocket and SSE routes, and routers added with `App::merge_axum_router`. With `jwt_auth` or
  `api_key_auth` set there, each of them needs credentials. To keep a route open, list it in
  [`public_routes`](../concepts/middleware.md#public-routes)

## JSON-RPC endpoint

With `jsonrpc` set, `POST /rpc` answers JSON-RPC 2.0 calls; `endpoint_path` changes the path. A request must have the
`Content-Type` `application/json`, with or without parameters such as `charset=utf-8`. A request with another content
type, or with none, answers 415 `unsupported_media_type`, and no method runs.

## MCP endpoint

In Rust, set `ServerConfig::mcp` to serve routes as tools of the [Model Context Protocol](https://modelcontextprotocol.io).
The language bindings and a serialized configuration cannot set it yet. It needs the cargo feature `mcp`, which `spikard` enables by default and
`spikard-http` does not; without it, an enabled setting is an error at startup.

To serve them with the defaults, use `ServerConfig { mcp: Some(McpConfig::default()), ..ServerConfig::default() }`. Both
types are in `spikard`.

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Serve the endpoint |
| `endpoint_path` | `/mcp` | Path of the endpoint |
| `server_name` | `spikard` | Name that a client gets |
| `server_version` | Version of `spikard-http` | Version that a client gets |

The tools are the routes that have tool metadata (`.tool(ToolInfo::new(name, description))`); a route without it is
not a tool. A route that cannot be a tool, or two tools of one name, stop the server at startup.

The endpoint speaks revision `2026-07-28` over streamable HTTP: `server/discover`, `tools/list`, sorted by name with 50
tools a page, and `tools/call`. It has no `initialize` handshake, no sessions and no batches. It refuses a request
whose `Origin` header names another host or port than the `Host` of the request.
This is not a full same-origin check: it does not compare the scheme, so a page served over `http` passes for a server
reached over `https` on the same host and port. The same is true for a `Host` without a port, which takes the default
port of the scheme of the `Origin`. It also does not protect against DNS rebinding. Set `api_key_auth` or
`jwt_auth`, also on a server that listens only on localhost.

The endpoint is a route, so the server settings apply to a request to it, such as `jwt_auth`, `api_key_auth` and
`rate_limit`. A `tools/call` then runs through the rate limit, the lifecycle hooks, the authentication and
authorization, the body limit, the timeout and the validation of the route of the tool, with the headers of the request
to the endpoint. The token of that request pays for the call if both have the same rate limit. A call whose
`arguments` cannot become a request only runs the rate limit, the built-in authentication and the timeout: no hook of the
route runs, so do not use a hook to admit or to audit such calls.

A call that the route answers with a 4xx or 5xx is a result with `isError: true`. Its `structuredContent` is the body
if that is a JSON object, such as the problem document of an error from the server. If such a response also has a numeric
`Retry-After` header, the endpoint adds its seconds to `structuredContent` as `retry_after`, and replaces a field of that
name from the body. The endpoint does not read the content type: a body that is a JSON object is also the
`structuredContent`, and any other text is only in `content`. A route that answers with a stream, or with a body that is
not UTF-8, cannot be used as a tool.

For a route with a response schema, the endpoint checks every successful result against the output schema of the tool,
whatever `response_validation` says and after the `on_response` hooks. A result that does not match, or that has no JSON
body, is a result with `isError: true` and the problem `response_validation_failed`.

## Request spans

The server opens one `tracing` span for every request, at `info` level and with the target `spikard_http::request`. There
is no setting to turn it on. Without a `tracing` subscriber it records nothing; the server does not install one. In Rust,
the application installs it.

The span is called `http.server.request`. Its field `otel.name` has the method and the template of the route, such as
`GET /users/{id}`. Other fields hold the status, the duration in milliseconds, the request ID, the trace ID and, for a 5xx
answer, the type of the error. The path of the request is in `url.path`. The query string and the body are not in the span.

A request can end without a response, because the client disconnects or the server aborts the connection at the shutdown
timeout. It has the status `499`, in the span and in the metrics. No client receives this status.

Below it, the server opens a span for each step that a request uses: `spikard.auth`, `spikard.hook` for each lifecycle phase
with a hook, `spikard.validation`, `spikard.dependencies` and `spikard.handler`. A JSON-RPC call has the span
`spikard.jsonrpc.call`, and a gRPC call `spikard.grpc.call`. A WebSocket connection has `spikard.websocket.connection` and a
stream of server-sent events `spikard.sse.connection`. These stay open until the connection ends, and the span of the request
closes after them; its duration field still counts only the time until the head of the response.

A request that the server refuses or fails has the code of the problem document in `spikard.problem.code`. What the
client does not receive is in `spikard.error.detail`: the cause of a failure, or the reason of a 401. If the language of
the handler raised an exception, its type is in `exception.type`. The server does not look inside the text of an
exception or a panic, so keep secrets out of it.

`recorded_headers` lists the request headers that the span shows in `http.request.headers`. The default is `accept`,
`content-length`, `content-type`, `host` and `user-agent`; an empty list shows none. The server does not start when the
list has `authorization`, `proxy-authorization`, `cookie`, `set-cookie` or a header that carries an API key.

### Trace context

The server reads the W3C headers `traceparent` and `tracestate`. A request with a valid `traceparent` stays in the trace of
its caller. Without one, or with a malformed one, it starts a new trace; the server does not refuse the request. The field
`trace_id` of the span has the ID of the trace.

In Rust, a handler reads the trace with `RequestData::trace_context`. To continue it in a call to another service, send
`trace_context().child().to_traceparent()` as `traceparent` and `trace_context().tracestate()` as `tracestate`.

## Metrics

The server records metrics through the [`metrics`](https://docs.rs/metrics) facade. It installs no recorder, and without
one it records nothing. In Rust, install a recorder before you build the application: the server looks for it once, when
it builds the router.

| Metric | Kind | Labels |
| --- | --- | --- |
| `http.server.request.duration` | histogram, seconds | method, route, status class, status code |
| `spikard.http.requests` | counter | method, route, status class, status code |
| `http.server.active_requests` | gauge | method |
| `http.server.request.body.size` | histogram, bytes | method, route, status class |
| `http.server.response.body.size` | histogram, bytes | method, route, status class |
| `spikard.rate_limit.rejections` | counter | route |
| `spikard.streams.active` | gauge | route, kind of the stream |

The labels are called `http.request.method`, `http.route`, `spikard.http.status_class`, `http.response.status_code` and
`spikard.stream.kind`. The route is the template, such as `/users/{id}`. A request that no route matches has the route
`_unmatched`, and so does a gRPC call. A method that HTTP does not define is `_OTHER`.

The duration ends with the head of the response, or when the request ends without one. The size of a request body is the
number of bytes that the server read. The size of a response body is recorded when the body ends. A stream is of the kind
`sse`, `websocket` or `body`; the last one is any other response body without a known length. A body that only the
compression leaves without a length is not a stream.

## Rate Limits

No rate limit applies until you set `rate_limit`, in ServerConfig for the whole server, or on one route. A request over
the limit gets a `429` problem document with a `Retry-After` header.

| Field | Meaning | Default |
| --- | --- | --- |
| `requests` | Requests that one key may send per period | 100 |
| `period_ms` | Length of the period in milliseconds | 1000 |
| `burst` | Requests that one key may send at once | the value of `requests` |
| `key` | `client_address` for one bucket per client, or `global` for one bucket in total | `client_address` |
| `max_keys` | Clients tracked at the same time | 100,000 |
| `ipv6_prefix_length` | Leading bits of an IPv6 address that name the client, from 1 to 128 | 64 |

An IPv6 client normally has a whole /64 network, so all addresses of one `ipv6_prefix_length` prefix share a bucket.
Set `128` for one bucket per address, or a shorter prefix such as `56` when one client holds several /64 networks. IPv4
addresses are not grouped, and an IPv4-mapped IPv6 address such as `::ffff:192.0.2.1` counts as its IPv4 address. The
rule applies to the peer and to the address that a trusted proxy names. A length outside 1 to 128 stops the server from
starting.

The bucket refills evenly: with 100 requests per 1000 ms, one request becomes available every 10 ms. Each server process
counts on its own.

An idle address leaves the table after its bucket is full again. When the table is full, new addresses share one bucket;
addresses that are already in the table keep their own.

### Behind a reverse proxy

The client address is the peer of the connection, so behind a proxy all clients share one bucket. Set `trusted_proxies`
in ServerConfig to the addresses of your proxies, as IP addresses or CIDR blocks such as `10.0.0.0/8`. For a request from
a listed proxy, Spikard reads `X-Forwarded-For` from the right and takes the first address that is not in the list. It
ignores the header from every other peer.

List only addresses that clients cannot use. A client on a listed address can send any `X-Forwarded-For` value and get a
new bucket each time.

## Validation

A route validates requests when it has a schema. No setting turns validation on or off for the whole server, and
Spikard does not check HTTP responses against their schema. See [Validation Flows](validation.md).

## TLS and HTTP/2 (via Reverse Proxy)

Spikard serves plain HTTP and has no TLS option. A reverse proxy or a load balancer terminates TLS. See
[TLS](deployment.md#tls) for proxy examples and [Bind address](deployment.md#bind-address) for containers.

## Verify It Works

Start the server from the basic example, then call its route:

```bash
curl http://localhost:8080/health
# Expected: {"status":"ok"}
```

The examples on this page do not serve API docs or limit requests. `/docs`, `/redoc` and `/openapi.json` exist only when
`openapi` is set in ServerConfig with `enabled` set to `true`, and `429` responses need `rate_limit`.

The `/docs` and `/redoc` pages load Swagger UI and ReDoc from `unpkg.com`, so the browser needs access to that host. Each
file has a pinned version and an integrity hash, and the browser refuses a file that does not match. The ReDoc page also
requests a logo image from `cdn.redoc.ly`; the page works if that request is blocked.

`/asyncapi.json` exists only when `asyncapi` is set with `enabled` set to `true`. `POST /asyncapi/parse` and
`POST /asyncapi/validate` also need `enable_dev_endpoints`. They are development tools that parse a spec, and compile a
schema, sent by the caller, so leave them off in production.
