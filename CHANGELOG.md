# Changelog

All notable changes to the Spikard project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- **Breaking (fixture authors):** every fixture with an `http` block must have a `behaviour`, which says what the handler does: `echo`, `fixed`, `raise`, `sleep`, `stream`, `record_hook` or `read_dependency`. `fixtures/schema.json` rejects any other value.
  - `expected_response` is read by the test assertion only. The generated harnesses no longer return it, so they no longer pass on responses the framework never produced.
  - A fixture that needs a feature outside its `handler` block names it in `features`.
  - `request_timeout.sleep_ms` is gone; use the `sleep` behaviour.
  - `handler.middleware` accepts known settings only; a misspelled one stops generation.
  - Generation fails when a binding has no API for a fixture and `crates/spikard-e2e-http/binding-gaps.json` does not record the gap. It also fails when a fixture left out for a recorded gap would pass on the 404 of an unknown path.
  - A generated harness exits with the list of failures if a route it is expected to register is refused.
- Every e2e suite now fails when it collects or skips a different number of tests than `fixtures/skips.toml` expects, or when its toolchain is missing. That file holds every skip with its reason, and the number of fixtures per category: change it together with the fixtures.
- **Breaking:** dependency injection is always compiled in the Rust crates.
- **Breaking:** `ServerConfigBuilder::build` returns `Result<ServerConfig, ConfigError>`. `provide_value`, `provide_factory` and `provide` no longer panic on a duplicate key; `build` returns the first registration error.
- The server logs one `info` event at startup, `server started`, with `server.address`, `server.port` and, when run through `App::run`, `route_count`. Route registration and SSE and WebSocket connection events moved from `info` to `debug` and use fields. `Server::run_with_route_count` is the direct equivalent.
- The Hex package ships its Rust sources under `native/spikard_nif/src` instead of `lib`.
- **Breaking:** every HTTP error that the server makes is an `application/problem+json` document with a registered `code`. This replaces empty and plain-text bodies, `{"error": ...}` and `{"detail": ...}`. [Migrating from v0.18 to v0.19](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/) lists the old shapes.
- **Breaking:** `HandlerResult` fails with `spikard::HandlerError` instead of `(StatusCode, String)`.
- **Breaking:** a 401 has one fixed detail and a `WWW-Authenticate` header; it no longer says which check failed. The server logs the reason, in the events `JWT authentication failed` and `API key authentication failed`.
- **Breaking:** the server and a route take the same authentication settings, `JwtConfig` and `ApiKeyConfig`. `JwtAuthConfig` and `ApiKeyAuthConfig` are gone.
  - A setting is on when it is present; `enabled` is removed. An unknown field is an error.
  - `JwtConfig.key`, a `JwtKeySource`, replaces `secret` and `public_key`. In JSON it is an object with a `type`: `secret`, `public_key_pem` or `jwks`.
  - `JwtConfig.algorithm` is a `JwtAlgorithm`, `audience` is a list, and `leeway_secs` replaces `leeway`.
  - `ApiKeyConfig.header_name` is optional and defaults to `X-API-Key`.
- **Breaking:** the server is not built with a route whose CORS policy allows the origin `*` together with credentials, nor with a route that has `authorization` when no `jwt_auth` applies to it. The first rule includes the policy of `WebSocketRoute::cors`, unless `WebSocketConfig::allowed_origins` is set. [Migrating from v0.18 to v0.19](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/) says what to change.
- **Breaking:** an authentication setting that cannot work stops the server at startup: a key source that cannot verify the configured algorithm, an HMAC secret shorter than 32 bytes, an empty audience or issuer, no API key, an empty API key, an invalid header name or an empty query parameter name.
- **Breaking:** a token must have an `aud` claim when `JwtConfig.audience` is set, and an `iss` claim when `issuer` is set. With an empty `audience` the claim is not checked, so a token that names an audience is accepted.
- **Breaking:** API keys are read from the header only. A key in the query string (`api_key`, `apiKey` or `key`) is no longer accepted. To accept one, set `ApiKeyConfig.query_parameter` to the name of the parameter; access logs, proxy logs and traces record the URL and the key in it.
- **Breaking:** API keys in `ApiKeyConfig` are `SecretString` values in Rust. Debug output of a configuration shows `[redacted]` in place of JWT secrets and API keys, and serializing a `JwtConfig` or `ApiKeyConfig` leaves them out. The language bindings still take plain strings.
- **Breaking (Rust):** `spikard_http::jwt_auth_middleware` is no longer public, and `api_key_auth_middleware` takes an `ApiKeyVerifier` as its state.
- **Breaking:** the body of a 500 from a handler or a hook, and the error object of a failed JSON-RPC call, no longer contain the text of the failure. The server logs it.
- **Breaking:** a dependency that cannot be resolved is a 500 `dependency_error` without the cause; a failed factory answered 503 before.
- **Breaking:** a binding handler that returns an invalid HTTP status, header name or header value answers 500 instead of 200 or a response without the header.
- **Breaking:** the fallback of a router passed to `App::merge_axum_router` or `App::attach_axum_router` is not used. Attach a wildcard route instead.
- **Breaking:** validation failures are in `ProblemDetails::errors`, not in `extensions["errors"]`; the JSON keeps the key `errors`. `ProblemDetails::with_extension("code", ..)` sets the `code` field.
- **Breaking:** `App::register_graphql_route` and `App::register_graphql_sdl_route` are removed from `spikard` and from every binding, together with `AppError::GraphQL` and the `DynamicSchemaConfig` and `FieldErrorSpec` re-exports. They served fixture schemas. In Rust, mount your own `GraphQLHandler` with `App::route`; the SDL types remain in `spikard_graphql`.
- **Breaking:** GraphQL schemas are limited by default. This applies to `SchemaConfig`, `QueryOnlyConfig`, `QueryMutationConfig`, `FullSchemaConfig` and `DynamicSchemaConfig` in Rust. To restore the old behavior:
  - Introspection is off: call `set_introspection_enabled(true)`, or start from `SchemaConfig::development()`.
  - Query depth is limited to 15: call `set_depth_limit(0)` for no limit.
  - Query complexity is limited to 1000: call `set_complexity_limit(0)` for no limit.
  - The other configuration types have no setters: set `introspection_enabled: true` and the limits to `None`. `DynamicSchemaConfig` names its limits `max_depth` and `max_complexity`.
- **Breaking:** `GraphQLExecutor::new` takes an `async_graphql::Schema::build(...)` builder instead of a finished schema, and applies the default limits. Use `GraphQLExecutor::with_config` to change them, or `GraphQLExecutor::with_introspection` to pass a finished schema.
- **Breaking:** `GraphQLExecutor::execute` takes a `GraphQLRequestPayload` and a `GraphQLRequestContext`. `DynamicGraphQLHandler::handle` is removed; use `execute_dynamic`.
- **Breaking:** GraphQL requests that fail before execution answer with an RFC 9457 problem document instead of a GraphQL `errors` array: 400 for malformed JSON or a malformed URL, 422 for a request of the wrong shape, 405, 413, 415 and 500, without the internal cause. There is no switch for the old format.
- **Breaking:** a GraphQL POST request must have a JSON content type, and `variables` must be an object or `null`.
- The size of a GraphQL request body is limited by `ServerConfig::max_body_size` instead of a fixed 1 MiB.
- GraphQL depth, complexity and introspection rejections carry `extensions.code`: `GRAPHQL_DEPTH_LIMIT_EXCEEDED`, `GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED` and `GRAPHQL_INTROSPECTION_DISABLED`. SDL schemas report disabled introspection as an unknown field, without a code.
- **Breaking (Rust):** `Handler::call` takes one argument, the `RequestData`, and `HandlerResult` holds a `spikard::HttpResponse` instead of an axum response. The fields of `RequestData` and `SseEvent` are read through accessors. [Migrating from v0.18 to v0.19](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/) shows each change.
- **Breaking (Rust):** `Handler::capabilities()` replaces `prefers_raw_json_body`, `prefers_parameter_extraction`, `wants_headers`, `wants_cookies`, `wants_request_extensions` and `static_response`.
- **Breaking (Rust):** `Dependency::resolve` and factory closures receive the request once, as `&RequestData`.
- **Breaking (Rust):** `RequestContext::json` follows the declared content type: JSON sent as `text/plain` to a route without a request schema answers 400.
- The JSON form of a request that a binding receives has `headers_multi`, `claims` and `request_id`. A body without a content type reaches the handler as parsed JSON instead of `null`.
- A response without a content type gets the one of its body: `text/plain; charset=utf-8` or `application/json`.
- **Breaking:** the settings of `ServerConfig` apply to every route: also to static files, the OpenAPI and AsyncAPI documents, `/docs`, `/redoc`, JSON-RPC, WebSocket and SSE routes, and routers added with `App::merge_axum_router`. This covers authentication, the rate limit, the timeout, compression and request IDs. To serve such a route without credentials, set `jwt_auth` or `api_key_auth` per route instead of on the server.
- **Breaking:** a route with a static response applies its own authentication, authorization, rate limit, CORS, request ID, timeout, compression, schema and lifecycle hooks.
- **Breaking:** `RateLimitConfig` counts `requests` per `period_ms` (default 100 per 1000 ms). `per_second` and `ip_based` are gone: use `requests`, and `key` with `client_address` (the default) or `global`. `burst` is optional and defaults to `requests`. `max_keys` caps the tracked client addresses, 100,000 by default; new addresses beyond the cap share one bucket. Unknown fields and unusable values are rejected.
- `ServerConfig.trusted_proxies` lists the reverse proxies whose `X-Forwarded-For` header names the client for rate limiting. It is empty by default, and then the header is ignored.
- **Breaking:** every JSON Schema, including those for WebSocket messages, SSE events and AsyncAPI payloads, is compiled by `SchemaValidator` with the same limits. Patterns run in linear time, so a `pattern` with lookaround or backreferences is refused when the schema is compiled. `$ref` resolves inside the document only, a schema is at most 1 MiB, and it is read as JSON Schema 2020-12 with `format` checked.
- **Breaking:** `POST /asyncapi/parse` and `POST /asyncapi/validate` are served only when `AsyncApiConfig::enable_dev_endpoints` is set; `enabled` alone serves `GET /asyncapi.json`.
- Request bodies are validated without being copied, unless they hold an uploaded file.
- **Breaking:** static file serving answers 404 for a path with a segment that starts with a dot, such as `.env` or `.git/config`, and for a symlink whose target is outside the configured directory. Set `allow_well_known` or `allow_external_symlinks` on `StaticFilesConfig` to opt out of a rule.
- **Breaking:** the server does not start when a static files directory does not exist, or when its `route_prefix` is `/` or does not start with `/`.
- **Breaking (Python):** `StaticFilesConfig` is a frozen dataclass instead of the native class, like the other configuration types. It has no `to_json` method.
- `StaticFilesConfig` implements `Default` in Rust, so its constructor arguments are optional in the bindings, `directory` and `route_prefix` included. The server refuses to start until both are set.
- The Swagger UI and ReDoc pages load exact asset versions with integrity hashes, both from `unpkg.com`; ReDoc no longer comes from `cdn.redoc.ly`. If a Content-Security-Policy applies to the pages, allow scripts and styles from `unpkg.com`. The ReDoc page also requests a logo image from `cdn.redoc.ly` and works when that request is blocked.
- **Breaking:** multipart uploads are limited by `ServerConfig::multipart`, or by the `multipart` setting of a route: at most 100 parts, 10 MiB per file, 1 MiB per text field and a filename of 255 bytes by default. A filename over its limit answers 400, any other excess 413. The whole body must fit in the body limit. A body is parsed as multipart only when its `Content-Type` is `multipart/form-data`.
- **Breaking:** `ServerConfig::max_body_size` and the body limit of a route apply to every route that reads a body, whatever its content type and schema. The limit of a route replaces the one of the server.
- Every response carries `X-Content-Type-Options: nosniff`; it overwrites another value that a handler sets.
- With request IDs on, an inbound `x-request-id` is kept only if it is 1 to 128 characters of `A-Z a-z 0-9 . _ -` and is sent once. Any other value is replaced by a generated UUID. `ServerConfig::enable_request_id` now also covers static file, documentation and JSON-RPC routes.
- **Breaking:** a WebSocket route closes the connection with code 1009 for a frame over 64 KiB or a message over 1 MiB, and answers a handshake with 403 `origin_not_allowed` when the `Origin` header is not the origin of the server. A handshake without an `Origin` header is accepted. `ServerConfig::websocket` and `WebSocketRoute::config` change the limits and the allowed origins.
- WebSocket and SSE routes answer 503 `too_many_connections` with `Retry-After` when 10,000 connections are open. `WebSocketConfig::max_connections` and `SseConfig::max_connections` change the number.
- **Breaking:** every request passes through the same steps in one order, whatever the source of its route is; [Middleware](https://goldziher.github.io/spikard/concepts/middleware/#request-pipeline) lists them. The effects:
  - A setting on a route replaces the one of the server: timeout, body limit, rate limit, compression, request ID and credentials. `request_id` with `enabled: false`, and `compression` with both encodings off, turn off the setting of the server for the route.
  - The rate limit counts a request before its credentials are checked, and every rejection by a later step has the CORS headers of its route.
  - An unknown path, and a method that a path does not accept, get the settings of the server. With `jwt_auth` or `api_key_auth` there, a request without credentials gets 401 instead of 404 or 405.
  - A JSON-RPC call runs the rate limit, credentials, hooks and schemas of the route that its method belongs to, also for each item of a batch. A call to an unknown method needs the credentials of the server. A single call takes one token of the rate limit of the server.
- **Breaking:** a JSON-RPC call whose handler or hook answers with a 4xx or 5xx status gets an error object instead of a `result`.
- **Breaking:** the `data` of a JSON-RPC error object is the problem document of the failure, with its registered `code`. It replaces `data.details`. A 429 has the seconds to wait in the member `retry_after`, and the body of a 4xx that the handler answered is in the member `body`, or takes the place of the document if it is one.
  - The error code follows from the status: `-32602` for 400 and 422, `-32001` for 401, `-32003` for 403, `-32004` for 404, `-32029` for 429, `-32603` for 500 and `-32000` for any other.
- **Breaking:** a JSON-RPC request with notifications only answers 204 without a body. An `id` of `null` is an identifier, so that call gets an answer.
- **Breaking:** an invalid item of a JSON-RPC batch gets its own `-32600` error and no longer fails the batch. A call needs `"jsonrpc": "2.0"`. The calls of a batch run at the same time, at most eight, and the answers keep the order of the calls.
- **Breaking:** a JSON-RPC method name that two routes have, that is not valid or starts with `rpc.`, and a method on a route with path parameters are errors when the router is built.
- **Breaking:** `JsonRpcMethodInfo::params_schema` validates the `params`. Without it the request schema of the route does.
- **Breaking:** the handler of a JSON-RPC method sees the HTTP method and the path of its route instead of those of the JSON-RPC endpoint. A panic in it ends that call with `-32603`; before, the whole request answered 500. An answer that is a stream is an error.
- **Breaking:** the hooks of `ServerConfig` and `App` run on every route, in the order of registration. `lifecycle_hooks` on a route only names hooks that the route relies on, and a name that is not registered for its phase stops the build. The `on_response` hooks also run for static files, documents, SSE and WebSocket routes, attached routers, gRPC calls and unknown paths.
- **Breaking:** validation runs between the `pre_validation` and the `pre_handler` hooks. Both receive the body, and what they change reaches the handler. `pre_handler` no longer runs for an invalid request. An `on_request` hook runs before the body is read; a body that it sets replaces the one of the client on every route.
- **Breaking:** `on_error` hooks run for every failure from the `on_request` hooks on: a failed hook, 401, 403, a rejected body, a missing dependency, an error of the handler, a panic, and any 5xx response. They do not run for an unknown route or method, the rate limit, a declared `Content-Length` over the limit, or a 4xx response that the handler returns. They run for each JSON-RPC call that fails.
- **Breaking:** the declared `Content-Type` alone decides how a body is parsed. A form field that occurs more than once is an array, and without a request schema every form value stays text. The body and the content type of a form reach the handler unchanged; its fields are in `RequestData::json`. A multipart body without a boundary answers 400.
- An empty body on a route with a request schema answers 400 instead of 422.
- **Breaking:** two routes with the same method and path, and paths that conflict, are an error when the router is built, also with the routes of an attached router. An attached route at the path of a handler route with a trailing slash answers there.
- **Breaking (Rust):** `RouterBuilder` replaces `server::build_router_with_handlers` and `server::build_router_with_attached_routers`.
- A panic anywhere in the request pipeline is a 500 problem with the request ID. A panic in a WebSocket handler closes the connection with code 1011, and a panic in an SSE producer ends that stream. The server logs each of them.
- `content_length_mismatch` stands for a body that does not have its declared length, also when the client closes the connection early.
- `max_body_size` applies to a whole gRPC request.
- A response that is a failure is not compressed.
- **Breaking:** `ServerConfig` has new limits. `None` is the default of a limit, and 0 turns it off. [Migrating from v0.18 to v0.19](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/) lists the old and the new fields.
  - `header_read_timeout_ms` (10 seconds) closes a connection without a complete request head.
  - `response_headers_timeout_ms` (30 seconds) replaces `request_timeout`, which had no default.
  - `stream_idle_timeout_ms` (60 seconds) closes a response stream, an SSE stream or a WebSocket connection that stays silent. Only events, body chunks and text or binary messages count; keep-alive comments, pings and pongs do not. It also closes a connection whose client takes no data of a response for that long.
  - `shutdown_timeout_ms` (30 seconds) replaces `shutdown_timeout`, and `handle_signals` replaces `graceful_shutdown`.
  - `max_body_size` defaults to 1 MiB instead of 10 MiB, and `None` is that default instead of no limit.
- **Breaking:** a `request_timeout` of 0 on a route turns the limit off. Before, every request to the route got 408.
- **Breaking:** a `body_limit` of 0 on a route turns the limit off. Before, every request with a body got 413.
- **Breaking:** `BackgroundTaskConfig.max_queue_size` limits the tasks that wait for a running one. Before, waiting tasks left the queue, so their number had no limit. With background tasks enabled, a `max_queue_size` or `max_concurrent_tasks` of 0 is an error when the server is built.
- **Breaking:** the server binds `ServerConfig::port` and no longer reads the port from the environment variable `SPIKARD_SERVER_PORT`.
- With request IDs off, the response to a failure of the server has a generated `x-request-id`, and the span of the request in the log has the same ID. A failed JSON-RPC call counts as a failure, although it answers 200. Other responses still have no ID.
- The error of `App::run` includes the cause, such as an address that is in use.
- **Breaking (Rust):** a WebSocket or SSE route takes a factory that creates one handler or producer for each connection, so two connections never share state. `App::websocket` and `App::sse` take the factory and return a `Result`; `App::websocket_route` and `App::sse_route` take a route with its own settings. [Migrating from v0.18 to v0.19](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/) shows each change.
- **Breaking (Rust):** `WebSocketHandler` has `on_open`, `on_message` and `on_close`, and sends through a `WebSocketSender`. `SseEventProducer::next_event` and `on_disconnect` take `&mut self`; `on_connect` is gone, use the factory.
- **Breaking (Rust):** a WebSocket handler gets every message as it arrived, binary messages and text that is not JSON included. `WebSocketRoute::format(MessageFormat::Json)` or a schema makes a route accept JSON text only; the client then gets a problem document for any other message.
- **Breaking:** a WebSocket connection that ends because its handler failed has close code 1011 with an empty reason. The reason was `internal error`.
- A WebSocket connection that is silent for too long closes with code 1001 and the reason `idle timeout`. One that the server aborts at the end of a shutdown gets code 1001 and the reason `server shutdown`, unless it takes no data for half a second.
- **Breaking:** the answer to a request or a message that does not match its schema lists at most the first 100 failures, or fewer when their locations and messages are longer than 64 KiB.
- **Breaking:** an SSE event that does not match the schema of its route is not sent. The client got `data: validation_error` in its place. The server logs the location and the kind of each failure, without the data, and the stream goes on.
- **Breaking (CLI):** the Rust skeleton of `spikard generate asyncapi` registers a factory for each channel, and `register_asyncapi_routes` and `build_app` return a `Result`. A WebSocket message that does not match the generated type gets a problem document; it had no answer before.
- **Breaking (Rust):** gRPC is a preview behind the Cargo feature `unstable-grpc`, which is off by default. `App::grpc_service` and `RouterBuilder::grpc` register a `GrpcService` with its own `GrpcConfig`. No language binding has gRPC handlers.
- With a gRPC service registered, the built-in server also speaks HTTP/2 without TLS on its port, to a client that starts with the HTTP/2 preface. HTTP/1.1 requests work as before. Without a gRPC service the server speaks HTTP/1.1 only.
- **Breaking (Rust, `unstable-grpc`):** a gRPC client gets the outcome of a call as a gRPC status. The status of a successful call is in the trailers. A call that fails before its response starts answers HTTP 200 without a body, with `grpc-status` and `grpc-message` in the headers. This includes a refusal by the server: 401 is `UNAUTHENTICATED`, 403 `PERMISSION_DENIED`, 408 `DEADLINE_EXCEEDED`, 413 and 429 `RESOURCE_EXHAUSTED`.
- **Breaking (Rust, `unstable-grpc`):** a client-streaming or bidirectional gRPC handler reads each message when it arrives. An invalid message is an error of the stream, after the messages before it.
- **Breaking (Rust, `unstable-grpc`):** `GrpcConfig::max_concurrent_streams`, the keep-alive settings and `request_timeout` take effect. A value of 0 is an error when the router is built.
- **Breaking:** `ServerConfig::enable_http_trace` and the trace layer of tower-http are gone. The server opens one `tracing` span, `http.server.request`, for every request, also for one that a limit or a timeout refuses. It has the method, the route template, the status, the duration, the request ID and the trace ID. It replaces the span `http.request`, whose field `request_id` is now `http.request.id`. `spikard_http::telemetry::names` has the names.
- The spans `resolve_dependencies`, `cleanup_dependencies` and `call` are gone. `spikard.dependencies` and `spikard.handler` take their place; the cleanup has no span.

### Added

- `ServerConfig::public_routes` lists the routes that need no credentials of the server. A pattern that matches no route stops the build. A listed route with `authorization` still needs the token of the server.
- Request bodies with the `Content-Encoding` gzip or brotli are decompressed. The body limit applies to the decompressed size too, and another encoding answers 415.

- `ProblemCode`: the registry of problem codes with status, title and type URI. `ProblemDetails` carries `code` and `errors`.
- `spikard_http::Error` (`spikard::HandlerError`), `BuildError` and `ServerError`.
- `GraphQLHandler` and `DynamicGraphQLHandler` accept GET: `query`, `variables` and `operationName` come from the URL. Only a query runs over GET; any other operation answers 405 with `Allow: POST` and is not executed. Register the handler on a GET route to use it.
- GraphQL resolvers can read the HTTP request (headers, cookies, dependencies and JWT claims) with `ctx.data::<GraphQLRequestContext>()`.
- `HttpResponse`, with JSON, text, bytes, byte streams and Server-Sent Events as bodies.
- `RequestContext::claims` returns the claims of a verified token.
- JWT verification with the RS, PS and ES algorithms and EdDSA, from a PEM public key or a JWKS URL. Keys from a JWKS are cached, and are fetched again for an unknown `kid` with a lower bound on the time between fetches. The JWKS source needs the Cargo feature `jwks`: on by default in `spikard`, off by default in `spikard-http`.
- `ServerConfig::security_headers` sets `Strict-Transport-Security`, `X-Frame-Options`, `Referrer-Policy` and the `frame-ancestors` directive of `Content-Security-Policy`. All are off by default, and an invalid value stops the server from being built.
- `App::start` and `Server::start` start the server and return a `ServerHandle` with the bound address, the state, `stop`, `wait` and `shutdown`.
- `ServerConfig::max_connections` limits the open connections, and `ServerConfig::stop_accept_window_ms` keeps the listener open for a time after a stop. Both are off by default.
- `RouteBuilder::stream_idle_timeout_ms` sets the idle timeout of one route.
- `ServerConfig::response_validation` checks JSON responses with a 2xx status against the response schema of their route. `Off` is the default, `Log` logs a mismatch and sends the response, and `Enforce` answers with a 500 `response_validation_failed` problem. Streams are not checked.
- `ServerConfig::expose_error_details` sends the cause of a 5xx to the client. It is off by default, and the server logs a warning when it is on.
- `ServerConfig::development()` returns settings for local development, and `ServerConfig::validate()` checks a configuration without starting a server.
- Java: `AppConfigurator.configure` sets the server configuration of an `App`.
- `ServerConfig::websocket` and `ServerConfig::sse` hold the settings of all WebSocket and SSE routes: limits, send buffers, pings, keep-alive comments, allowed origins and subprotocols.
- The factory of a WebSocket or SSE route gets the request, a connection ID and a `Cancellation` that fires when the connection is over. An error of the factory is an ordinary problem response. `SseContext::last_event_id` lets a producer resume.
- A WebSocket handler can send at any time, from `on_open` or from a task that holds a clone of the `WebSocketSender`. `send` waits while the buffer of the connection is full, and `try_send` returns the message.
- A WebSocket handler can close the connection with its own code and reason, and `on_close` tells it once how the connection ended.
- The server pings WebSocket clients every 30 seconds. `WebSocketConfig::ping_interval_ms` sets the interval; 0 sends none.
- `SseConfig::keep_alive_ms` and `SseConfig::keep_alive_text` set the interval and the text of the keep-alive comments; an interval of 0 turns them off. `SseConfig::buffer` limits the events that wait for a slow client. The producer waits while the buffer is full.
- `WebSocketRoute::from_asyncapi`, `SseRoute::from_asyncapi` and `ChannelSchemas::from_asyncapi` check the messages of a route with the schemas of an AsyncAPI 3 channel. `receive` operations describe the messages of the client and `send` operations those of the server; a reply goes in the other direction. The client gets a 422 problem document for a message that does not match, and the connection stays open.
- `ServerConfig::recorded_headers` lists the request headers that the span of a request shows. A header with credentials in the list is an error at startup.
- The span of a request has the code of the problem in `spikard.problem.code`, the cause that the client does not receive in `spikard.error.detail`, and the type of a host exception in `exception.type`. The log event of a failure has the exception type too, and a refused request logs its code at `debug` level.
- Below the span of a request, the server opens spans for authentication, each lifecycle phase with a hook, validation, dependencies and the handler, and for each JSON-RPC and gRPC call. Each WebSocket connection and each stream of server-sent events has a span until it ends, with its number of messages or events and the reason of its end.
- The server reads the W3C headers `traceparent` and `tracestate`. A request with a valid `traceparent` stays in the trace of its caller; any other request starts a new trace and is not refused. In Rust, `RequestData::trace_context` returns the trace, and `TraceContext::parse` reads the headers. The JSON form of a request that a binding receives has the key `trace_context`.
- The server records metrics through the `metrics` facade: number and duration of requests, active requests, body sizes, refusals of the rate limit and open streams, by method, route template and status. It records nothing unless the application installs a recorder before it builds the router. `spikard_http::telemetry::names::METRICS` has the names and the labels.
- `ServerConfig::health` turns on a liveness and a readiness endpoint, `/livez` and `/readyz` by default. They need no credentials. Readiness answers 503 after the server was told to stop, and when a check that `App::readiness_check` registered fails or takes too long. With `health`, `stop_accept_window_ms` is 1000 by default. The endpoints are off by default.

### Fixed

- A gRPC message over `max_message_size` fails with `RESOURCE_EXHAUSTED`. Hooks and logs see a 413 without `Retry-After` for a unary or server-streaming request.
- Cookies are read from every `Cookie` header of a request, not only from the first one.
- Generated Rust JSON-RPC modules log the cause of a failed method instead of returning it to the client. They need the `tracing` crate.
- JSON-RPC method handlers receive the `params` of their call as the request body (`body` and `raw_body`), for single calls and for each batch item. Before, every handler received an empty object.
- `ServerConfigBuilder` keeps the dependencies registered before it was cloned; the next `provide*` call dropped them.
- WebSocket message content and close reasons no longer reach the logs.
- Python, Ruby and Elixir: `App` applies its `ServerConfig` when it runs; it was ignored before, so check the options your application already sets. `host` must be an IP address: `localhost` now stops the server from starting. `workers` still has no effect. An invalid value raises an error that names the option: `ValueError` in Python, `ArgumentError` in Ruby, `ErlangError` in Elixir. The low-level Python `spikard.service.App` still uses the defaults.
- PHP: `App::run()` starts the server; the native function it calls was missing. The new `App::config(ServerConfig $config)` sets the server configuration. PHP serves one request at a time, so `workers` must be 1.
- `UploadFile` keeps its `content` when it is deserialized; it was always empty. Content marked `content_encoding: "base64"` is decoded. `content` is still left out of serialized output.
- Multipart uploads that are not valid UTF-8 reach handlers intact: `content` is base64 and `content_encoding` is `"base64"`. Before, depending on the route, `content` was lossy text, a `<binary data, N bytes>` marker, or base64 without the flag.
- `config.m4`, used by the PIE source-build fallback, skipped the cargo build because it tested a variable PHP never sets. It now runs the build, copies `libspikard_php` (it named `libspikard-php_php` before) to `modules/spikard_php.so`, and no longer links an empty module over it.
- The Java binding looks up `spikard_upload_file_content` when it loads; the C library now exports it.
- A GraphQL depth limit above 32 takes effect, up to 64. Before, every query nested more than 32 levels deep was rejected.
- Disabling GraphQL introspection no longer rejects queries that only mention `__schema` or `__type` in a string, a comment or an alias.
- Repeated request headers, and values that are not UTF-8, reach a Rust handler.
- The cleanup of a dependency runs once, also when the request is cancelled, the handler panics or a later dependency fails.
- A JWT whose `aud` is a single string is accepted.
- API keys are compared as SHA-256 digests in constant time, and are hashed once instead of per request.
- Every configured API key header is marked as sensitive, on the server and on single routes, so a trace that records headers does not show the key.
- `RateLimitConfig.per_second` was applied as the number of seconds between two requests, so the default allowed one request per 100 seconds after the burst. Limits now follow the configured rate, and idle client addresses are removed from memory.
- The `loc` and `ctx.unexpected_field` of a validation error name a property exactly, also when its name contains `/`, `~` or a quote.
- The Swagger UI and ReDoc pages escape the configured spec path and title.
- A response of a route with CORS keeps the `Vary` header that the handler sets.
- A request body that takes longer than one second to arrive is no longer refused. `response_headers_timeout_ms` covers the arrival of the body, and a body that stalls past it answers 408.
- Headers that an `on_request` hook changes reach authentication, the later steps and the handler.
- `App::config` keeps the hooks that were registered before it. They run after those of the configuration.
- A stop finishes the requests in progress and the queued background tasks, and ends within `shutdown_timeout_ms`. An open event stream no longer keeps the server running, and a WebSocket handler that does not return is dropped.
- A stop with background tasks enabled no longer waits a second when no task is queued, and the results of finished background tasks no longer stay in memory until the server ends.
- `CompressionConfig.quality` sets the quality of the compressed responses, on the server and per route. Before, each encoding used its default level. A quality over 11, or over 9 when only gzip is on, is an error when the server is built.
- Each SSE connection gets all events of its own producer. Clients of one route used to split the events between them.
- `SseEventProducer::on_disconnect` runs once for every connection, also when the client goes away, the producer panics or the server aborts the connection. It ran only after the producer had ended.
- A stop waits for `on_close` and `on_disconnect` to return. After the server has aborted the connections, they have one second.
- Binary WebSocket messages reach the handler. The server sent them back to the client before.
- `validate_message` and `POST /asyncapi/validate` follow a `$ref` inside a message schema, a channel that is a `$ref`, and a reference to a name with an escaped slash, such as `#/channels/orders~1new/messages/NewOrder`.
- `validate_message` and `POST /asyncapi/validate` return an error for a message whose `$ref` points to nothing. Before, every payload was valid.

### Removed

- **Breaking (Rust):** `StructuredError` and `shield_panic`. Use `ProblemDetails`, and `catch_unwind` in your own code.

- **Breaking:** `ServerConfig::grpc`, in Rust and in every binding, and `GrpcConfig::enabled`. They had no effect. In Rust, `GrpcHandler::rpc_mode` is removed too; `GrpcService::method` sets the mode.
- **Breaking:** the Cargo features `di` (`spikard`, `spikard-core`, `spikard-http`), `wasm` (`spikard-http`) and `subscription` (`spikard-graphql`). `wasm` and `subscription` gated no code. GraphQL subscriptions are not supported.
- **Breaking:** `RawResponse`, `StaticAsset` and the `bindings` modules of `spikard-core` and `spikard-http`. Nothing in Spikard used them. `spikard-core` no longer depends on `brotli` or `flate2`.
- **Breaking:** `spikard_http::Server::init_logging`. The library no longer installs a `tracing` subscriber; the application does.
- **Breaking:** the `ProblemDetails::TYPE_*` constants (use `ProblemCode::type_uri`) and `ProblemDetails::internal_server_error_debug`.
- The `SPIKARD_WS_TRACE` environment variable. WebSocket frames are `trace` events with a kind and a size.
- The Ruby gem no longer ships `spikard/service_http_additions.rb`, which nothing loaded and which defined methods on `Object`.
- **Breaking (Rust):** `HandlerResponse` and `RequestContext::request()`. Use `HttpResponse` and `RequestContext::data()`.
- `SseEvent` from every binding. No binding could register a Server-Sent Events route with it; `TestingSseEvent` stays.
- **Breaking:** `GraphQLRouteConfig::enable_playground` and `is_playground_enabled`. The setting had no effect.
- **Breaking (Rust):** `WebSocketState`, `SseState`, `websocket_handler`, `sse_handler`, `App::websocket_with_schemas` and `App::sse_with_schema`. Use `WebSocketRoute` and `SseRoute`.

## [0.18.0] - 2026-12-24

Moves the code generator to alef 1.0 and regenerates every binding, E2E suite and test app.

### Changed

- **Breaking:** minimum supported versions raised: Python 3.11, Node.js 22, Ruby 3.3, PHP 8.3, Elixir 1.17, Go 1.27, Android API 24, Dart 3.13, macOS 26, Rust 1.99.
- **Regenerated with alef 1.0.3** (from 0.109.0). Python option enums subclass `StrEnum`, and the Homebrew smoke tests move from shell scripts to bats suites.
- **Breaking (alef 1.0):**
  - Java and C# trait-bridge write-back methods return the updated value instead of `void`.
  - Elixir returns structs with defaults as `%Module.Type{}` and internally tagged enums as string-keyed maps.
  - Node, WASM and Ruby report an object as busy if a synchronous method is called while an async call holds it.
  - The C ABI and JNI, and the bindings built on them, run async work and host callbacks on library threads.
  - A Python async call in a child forked after the parent used the runtime raises `RuntimeError`.
- **Breaking:** JWT authentication with an empty secret now answers 500 `Invalid JWT configuration`; jsonwebtoken 12 rejects empty HMAC keys.
- Documentation moved to <https://goldziher.github.io/spikard/>; the project no longer owns `spikard.dev`.
- **Breaking:** RFC 9457 error `type` URIs moved from `https://spikard.dev/errors/<name>` to `https://goldziher.github.io/spikard/errors/<name>`. Clients that match on `type` must update.
- Upgraded the Rust dependencies across major versions: `jsonschema` 0.67, `jsonwebtoken` 12, `serde-saphyr` 3, `scythe-core` 0.22, `jiff` 1, `lru` 0.19.

### Removed

- **Breaking:** the Swift binding no longer exposes `ProblemDetails`: alef cannot generate its flattened extension map ([xberg-io/alef#1234](https://github.com/xberg-io/alef/issues/1234)).

### Migration

- Upgrade the language runtime to the minimum version under Changed before you upgrade Spikard.
- Java and C#: use the value that a write-back method returns.
- Elixir: match structs with defaults as `%Module.Type{}`, and read internally tagged enums with string keys.
- Node, WASM and Ruby: do not call a synchronous method while an async call on the same object runs.
- C ABI, JNI and the bindings built on them: make host callbacks safe to run on another thread.
- Python: start worker processes before the first async call, or with the `spawn` method.
- JWT: set a secret that is not empty.
- Error `type` URIs: replace the prefix `https://spikard.dev/errors/` with `https://goldziher.github.io/spikard/errors/`.
- Swift: decode the problem details JSON with your own type.

## [0.17.2] - 2026-10-09

Upgrades the code generator from alef 0.85.15 to 0.107.11 and regenerates every binding, E2E suite
and test app, alongside a refresh of the Rust and per-language dependencies.

### Changed

- **Regenerated with alef 0.107.11** (from 0.85.15). The 0.107 extractor resolves sibling modules
  correctly, so several previously-missed `pub fn`s now reach the binding surfaces; the Rust-only
  helpers below are marked accordingly.
- **Upgraded the Rust dependency set**: `utoipa` 5→6, `jsonschema` 0.55→0.58, `minijinja` 2→3,
  `asyncapiv3` 0.1→0.2, `protox` 0.9→0.10, `scythe-core` 0.18→0.20, `rmcp` 3.2→3.5,
  `jsonwebtoken` 11.0→11.1.
- **Refreshed the per-language dependency lockfiles** (Python, Node, Dart, Elixir, Java, Ruby, PHP).
- **Upgraded the GitHub Actions references**, including `actions/checkout` v7, `setup-java` v6,
  `setup-go` v7 and `astral-sh/setup-uv` v10.

### Fixed

- **Ported to the `utoipa` 6 `RefOr` wrapping** and the **`minijinja` 3 `set_syntax` API** (the
  `set_trim_blocks`/`set_lstrip_blocks` environment setters were removed in 3.0).
- **Marked the Rust-only helpers `#[doc(hidden)]`** — `build_multipart_body`,
  `encode_urlencoded_body`, `MultipartFilePart`, `HookRegistry::register_from_list`, and the
  `lifecycle::adapter` `error`/`serial` helpers. alef 0.107's corrected module resolution began
  extracting them into every binding, where their `Body`/`serde_json::Value`/`impl Display`
  signatures have no faithful mapping.
- **`crates/spikard-cli`'s MCP smoke test uses `rmcp`'s `ClientConfig`**, replacing the deprecated
  `ClientInfo` alias that `-D warnings` rejected.
- **`ci-validate` installs the pinned `clang-format` 22.1.8 and `shfmt` 3.14.1 before
  `alef:verify`** (mirroring `reusable-validate.yml`), so the byte-level freshness check reproduces
  the committed generated Java and shell scripts instead of the runner image's differing formatter.
- **`e2e/zig/build.zig` no longer calls the removed `b.pathFromRoot`.** It was a stale, unmarked
  generated file still written for Zig 0.16; regeneration emits the 0.17 template.

## [0.17.1] - 2026-09-09

Upgrades the code generator from alef 0.85.7 to 0.85.11 and regenerates every binding, E2E suite
and test app. The Java and C# bindings change substantively; the rest is version stamping.

### Fixed

- **The Java binding never declared the application surface.** `NativeLib.java` listed no
  `spikard_app_*` symbol at all — not `spikard_app_new`, not `spikard_app_register_route`, not any
  of the fifteen — and `App.java` carried no `responseFree` upcall stub, though the C export had
  grown one. The generator's Java backend marks a service owner `binding_excluded` so the plain
  type pipeline does not emit a duplicate class beside the service class, then folded those marks
  into its own exclusion set and asked, in effect, whether a service is excluded for being a
  service. The answer was yes, for every consumer, so no service class was ever emitted. What
  shipped was an `App.java` left over from before that mark existed, frozen and drifting until
  every route registration returned non-zero. `spikard_free_bytes` was missing from the symbol
  table for the same reason.

- **C# typed exceptions lost their native numeric code.** An exception dispatched by message
  prefix — `GraphQLException`, `IntrospectionDisabledException`, `ComplexityLimitExceededException`
  and the rest — was constructed without its code, so `Code` read as its default and the numeric
  identity of the failure disappeared at the moment it became typed. `Code` is now
  `{ get; private set; }`, stamped through a generated `WithNativeCode` helper, and every existing
  public constructor is unchanged.

- **`FfiJsonExtensions.cs` was never emitted,** though the service-API surface calls into it
  unconditionally. It is now part of the C# package.

### Changed

- **Generated C# is no longer reformatted by poly.** Poly delegates `.cs` to an external
  clang-format whose layout is not stable across its own versions, so two machines on identical
  toolchains committed different bytes for the same generated file and the freshness gate failed
  for a reason invisible in either diff. Alef already emits C# in the layout `dotnet format`
  accepts, so the committed bytes now equal what the generator produces. This reindents the whole
  C# package — the churn across `packages/csharp` is that one change, not a behavioural one.

- `alef.toml` and the `alef` dependency in `spikard-alef`, `spikard-alef-ext` and
  `spikard-e2e-http` move to 0.85.11.

### Known issues

- `test_apps/rust/Cargo.lock` still resolves `spikard` to the published 0.17.0 while its manifest
  asks for 0.17.1, because the test app links the crate from crates.io by design and 0.17.1 does
  not exist there until this release publishes. The same one-version lag was committed for 0.17.0
  (against `0.17.0-rc.11`). It clears on the first regeneration after publication.

## [0.17.0] - 2026-09-08

### Changed

- **Upgraded the code generator from alef 0.60.2 to 0.85.6**, and regenerated every binding and
  E2E suite. The previous pin was never released — no `v0.60.2` tag or GitHub release ever
  existed — so `install-alef` returned 404 in every CI workflow and in the root `prepare` job of
  the publish workflow, and both of its source-build fallbacks failed too.
- The `alef` dependency in `spikard-alef`, `spikard-alef-ext` and `spikard-e2e-http` now resolves
  from crates.io instead of a local filesystem path. That path pointed outside the repository, so
  it resolved on exactly one machine and failed `cargo metadata` for the entire workspace
  everywhere else — which is why every Rust CI job was red.
- `alef.toml` migrated to the 0.85 schema. alef 0.61.0 made unknown keys fatal and 0.82.0 removed
  `[crates.build_commands.*]`, `[crates.lint.*]` and `[crates.update.*]` outright, so 31 tables
  and 5 dead keys are gone. There is no replacement key — alef's built-in defaults now run.
- `mix dialyzer` moved from `[crates.lint.elixir]` into a new `elixir:typecheck` task. It was the
  only check in the removed tables with no other home; the rest are already covered by poly, the
  existing per-language tasks, or the CI actions.
- `[crates.e2e.snippets]` removed. Its output directory `docs/snippets-generated` has never
  existed and nothing consumes it, but alef now hard-fails generation on missing snippet
  coverage — 6391 gaps — so the unused config blocked every regeneration.
- `WebSocketMessage` now crosses the Node boundary as a tagged object carrying its payload,
  rather than a `string_enum` that silently dropped it.

### Fixed

- **The commit gate lint-checked with a different Rust than the project pins.** poly's
  whole-workspace hooks run inside a snapshot of the git index, and `rust-toolchain.toml` is
  gitignored so each CI job can pin its own toolchain — a Windows publish leg on nightly, an MSRV
  matrix. The pin was therefore absent from the snapshot, rustup fell back to the host default,
  and the gate denied lints that do not exist at the pinned 1.95, rejecting code CI accepts. Since
  the offending files were `alef:hash:`-stamped generated output, each one cost a full alef
  release to clear. Fixed upstream in alef 0.85.6, which now emits
  `[hooks] snapshot_include = ["rust-toolchain.toml"]` into `poly.toml`.
- **`uv-bump` could not be installed, taking down every CI job that sets up Python.** `uv.lock`
  pinned it to a commit in a fork repository that has since been deleted — `git ls-remote` and the
  GitHub API both 404 — so `Setup Python` failed in CI Validate, all four CI Rust jobs and the E2E
  legs before any project code ran. It is a dev dependency invoked by no task, script or workflow;
  the `[tool.uv]` git source override is dropped so it resolves from PyPI.
- **Six `useless_borrows_in_formatting` errors in the generated Swift bridge crate.** The alef
  getter template emitted `format!("{:?}", &self.0.field)`; `format!` already takes its arguments
  by reference. Fixed in the generator (alef 0.85.6) rather than the hash-stamped output.
- **The publish workflow did not serialize a `workflow_dispatch` against the matching `release`
  event.** A dispatch keys the concurrency group on the bare tag while a release keys it on the
  fully-qualified `refs/tags/…`, so for 0.17.0-rc.11 both ran 25 seconds apart and fought over
  the same Maven coordinates and the same GitHub release assets, each failing jobs the other had
  already claimed. Both event types now normalize onto one key.
- **The release gates probed the wrong npm package.** The WASM binding publishes as
  `@spikard/node-wasm`, but the publish workflow's exists-check and the published-package tests
  probed `@spikard/wasm` — an unrelated package stuck at 0.9.1. The exists-gate was therefore
  always false and the post-release check always reported the package missing.
- `alef.toml`'s `alef_version` and the `alef` dependency in the three Cargo manifests had nothing
  keeping them in step, and had drifted twice. A new `alef:check-pin` task asserts they agree and
  runs as part of `alef:verify`.
- `spikard-http.toml` drives extension codegen but fed no hash and appeared in no workflow
  `paths:` filter, so editing it produced a silently stale tree. It now triggers CI.
- `Response::default` and `ProblemDetails` gained readable concrete defaults and
  `GraphQLSubscriptionSnapshot` gained `Default`. The generator resolves only literal per-field
  values, and the PHP backend reads fields it cannot express as constructor parameters out of a
  `Default` impl; without these, generation failed outright.
- The wasm binding failed to compile once the generator began emitting delegating `Default`/`From`
  bodies for config types: those bodies were qualified with the *source* crate path, which the
  wasm crate does not depend on, giving `E0433` at every site. Fixed in alef 0.85.3 by routing
  them through the same `core_crate_override` remap the rest of the backend already used.
- The Ruby gemspec pinned `rb_sys < 0.9.128` against a generated Gemfile requiring `>= 0.9.130`,
  leaving the two constraints with no intersection. The cap was a stale generated value.
- Bumped `h2` to 0.4.19 for RUSTSEC-2026-0258 (unbounded empty DATA frames), and dropped three
  advisory exceptions that no longer match anything in the tree (two for pyo3 0.28.3 — pyo3 is
  now 0.29 — and one for `paste`).
- Upgraded workspace dependencies: `brotli` 8.0 → 9.0, `jsonschema` 0.49 → 0.55, `rmcp` 3.1.2 →
  3.2.0, `scythe-core` 0.13 → 0.18, `serde-saphyr` 1.0.1 → 1.2.0, `tungstenite` 0.29 → 0.30,
  `uuid` 1.24 → 1.26 and `tower-http` 0.7.0 → 0.7.1.
- Removed 571 lines of dead FFI: `crates/spikard-ffi/src/lifecycle_ffi.rs` and `test_client_ffi.rs`
  were orphaned in June when `a923b20af` dropped their `include!` lines. Neither file had been
  compiled since — 14 `extern "C"` symbols that no binding could have linked against — and nothing
  in the repository referenced them. `examples/test_config_deser.rs` went with them: a scratch file
  whose `println!` calls tripped the newly generated `print_stdout = "deny"` lint.
- Deleted `packages/swift/rust/Cargo.lock`. That crate is a member of the root workspace, so cargo
  resolved it from the root lock and never read this one; it was stale cruft that only looked
  authoritative.

## [0.17.0-rc.11] - 2026-08-06

### Fixed

- FFI generation now maps middleware DTOs through the public `spikard` facade and excludes the Axum-only authorization
  middleware implementation, keeping generated C and Swift Rust crates buildable.

- Documentation snippets now use extension-owned, language-native AsyncAPI and WebSocket recipes instead of treating
  protocol fixtures as ordinary function calls.

- **codegen/protobuf**: the schema parser mishandled single-line message and enum
  blocks (`message X { field = 1; }`). It seeded brace depth from the opening brace
  only, ignoring a closing brace on the same line, so the block stayed "open" and
  swallowed every following definition — dropping later messages and top-level enums,
  and never parsing the inline field. It now counts both braces on the header and
  parses inline bodies (message, enum, and service parsers).
- **codegen/python**: generated Protobuf and AsyncAPI Python failed `ruff` import
  sorting (`I001`). The Protobuf generator emitted `google.protobuf` after the
  `TYPE_CHECKING` guard, and the AsyncAPI websocket/sse handler left a blank line
  between `import msgspec` and `from spikard import ...`. Both import blocks are now
  isort-clean.

### Changed

- **ci**: the Rust quality gate validates generated Python through `poly` rather than a
  standalone `ruff`; CI Validate installs the Go, Ruby, Dart, and Elixir toolchains
  that poly's whole-project hooks require; and the PHP binding lint runs with
  `--no-workspace`.

## [0.17.0-rc.5] - 2026-07-27

### Fixed

- **java/csharp**: regenerate all bindings on alef 0.48.4, which fixes the Java
  Maven publish (enforcer minimum-version floor was set too high) and the C#
  NuGet publish (missing `runtime.json.template`). The `publish-nuget` job now
  renders `runtime.json` from the template before `dotnet pack`.

### Changed

- **go/ruby**: apply the spikard-alef-ext transform-hook cleanups — inject the
  alef generated header into headerless Go binding files so golangci-lint skips
  them, and extend the scaffolded Steepfile with spikard-specific impl ignores
  so `steep check` stays clean.

## [0.16.1] - 2026-07-02

### Fixed

- **dart**: refresh `packages/dart/rust/Cargo.lock` so the publish pipeline's
  `cargo build --locked` succeeds — the workspace-excluded dart crate's lock was left stale by
  version bumps, which had blocked the Dart native build (and thus pub.dev publishing) on prior
  releases.

### Changed

- **docs/readme**: rewrote README templates to the sibling-repo hero/collapsible pattern; corrected
  deferred guides/playbooks/ADRs against the shipped API; rebranded the docs accent to the new
  pixel-art identity's electric blue.
- **governance**: replaced prek with poly across `.ai-rulez`.

## [0.16.0] - 2026-07-02

### Fixed

- **e2e harness**: `response_body_field` corrected from `content` to `body` to match all fixtures —
  generated harnesses were extracting empty response bodies (~502 failing e2e tests per language).
- **FFI/Go**: the generated C header now forward-declares the service-owner type
  (`typedef struct SPIKARDApp SPIKARDApp;`), fixing the "unknown type name" break in the Go/C
  bindings (via alef v0.30.9).
- **PHP**: restored the package `composer.json` and wired poly into the php CI job.
- **Docs**: corrected package names, removed a `Spikard`→`App` rename leftover and fabricated APIs
  across guides/snippets, and fixed broken reference links.

### Changed

- Consumed alef v0.30.9 and regenerated all bindings; upgraded workspace dependencies
  (rmcp 2.0, axum-test 21, and others).
- New pixel-art brand identity (logo, favicon, social card).

## [0.16.0-rc.4] - 2026-06-25

### Changed

- **e2e: server-pattern harness generation now lives in the `spikard-e2e-http` alef extension.**
  The HTTP-server-under-test harness programs (`app_harness.*` / `harness_main.*`) and their spawn
  setup for all ten server-pattern languages (node, python, php, ruby, elixir, go, java, dart, swift,
  wasm) are emitted via `Extension::emit_e2e` rather than alef's built-in generators. The shared
  client-pattern e2e (mock-server, per-test request bodies, scaffolding) stays generic in alef.
- **Re-pinned alef to v0.28.1.** Brings per-variant constructors for data enums across the PyO3 /
  magnus / php / extendr / rustler backends (e.g. `Shape.circle(radius)`) and the modularized binding
  generators. Bindings regenerated accordingly.

### Fixed

- **Ruby `errors.rb` indentation.** The magnus HTTP-extension emit now nests the generated error
  classes (and their doc comments) correctly inside the `module {Crate}` / `module Errors` wrapper, so
  regeneration no longer produces col-0 classes / mismatched comment indentation.
- **`version:set` / `version:sync` use the extension-aware binary.** `.task/tools/version-sync.yml`
  invoked the stock `alef` binary, which lacks `Extension::emit_e2e` and deleted the server-pattern
  e2e harness files on regeneration; it now uses `cargo run -p spikard-alef`.

- **Publish: multi-platform native builds across the board.** The publish pipeline shipped
  linux-x86_64-only (or source-only) artifacts while the committed manifests advertised
  multi-platform support, so consumers on other platforms hit 404s / source-compile fallbacks.
  The consolidated single-runner `build-ffi-assets` is split into per-platform matrix jobs
  (`build-go-ffi`, `build-c-ffi`, `build-java-natives`, `build-csharp-natives`) over
  linux-x64/arm64, macos-arm64, windows-x64 with a glibc-2.28 floor on the gnu legs; the Maven
  jar and NuGet package now download and stage **all** platform natives before packing.
  (`.github/workflows/publish.yaml`)
- **Publish: C# nupkg shipped zero native libs.** `build-ffi-assets` wrote C# natives to
  `packages/csharp/runtimes`, but the csproj packs `runtimes/**` relative to
  `packages/csharp/Spikard/`, so the runtimes were never bundled. `publish-nuget` now stages into
  `packages/csharp/Spikard/runtimes/<rid>/native/`.
- **Publish: Swift was unimplemented.** Added `swift-artifactbundle`, `swift-package`,
  `update-swift-package-manifest` (substitutes `__ALEF_SWIFT_CHECKSUM__` and pushes the
  `release/swift/<version>` branch the Swift e2e/test-app pins), and `upload-swift-bundle`.
- **Publish: Zig tarball shipped no FFI libs.** `publish-zig` now depends on `build-c-ffi`, lays
  the per-platform libs out by RID, and passes `multi-platform-ffi-dir`/`module-name`/`ffi-lib-name`
  so `zig fetch` consumers can link.
- **Publish: PHP PIE binaries were never built.** `composer.json` advertises pre-packaged binaries
  (`php_spikard_php-*.tgz`), but no `package-php-pie` step produced them. `build-php` is now a
  `php 8.2–8.5 × {linux-x64/arm64, macos-arm64, windows-x64}` matrix and `upload-php-pie-release`
  attaches the archives to the release.
- **Publish: Ruby shipped a source-only gem.** `build-ruby` now runs `rake compile && rake build`
  across a platform matrix to emit platform-tagged gems, and `publish-rubygems` uses OIDC trusted
  publishing (`id-token: write` + `gem update --system`) instead of a legacy API key.
- **Publish: CLI shipped linux-x64 only.** `build-cli` is now a 4-target matrix (+ Windows `.zip`).
- **Publish: Dart published source with no natives.** Added `dart-server-natives`, `dart-package`,
  `assemble-dart-bundle` (stages natives into `lib/src/native/<rid>/`), and `trigger-pubdev`;
  `publish-pubdev.yaml` now consumes the assembled artifact and is idempotency-gated on `pub_exists`.
- **Publish: hardening.** `publish-node` now `wait-for-package`s its platform sub-packages before
  the main publish (no install-race); `publish-pypi`/`publish-node`/`publish-wasm` gained `is_tag`
  guards; `finalize` skips on partial failure (`!contains(needs.*.result, 'failure')`).

## [0.16.0-rc.3] - 2026-06-21

### Fixed

- **Publish: Hex release assets.** The `upload-release-assets` glob in `publish.yaml` used `spikard_nif-*.tar.gz`, but the Elixir NIF build emits `libspikard_nif-*.tar.gz` (with the `lib` prefix), so zero NIF tarballs were attached to the release and the `Publish Hex` job failed downloading them. Corrected the glob.

### Changed

- **Regenerated all language bindings against [alef v0.25.58](https://github.com/kreuzberg-dev/alef/releases/tag/v0.25.58)** (from 0.25.50) and pinned the binding generator to that release tag. This carries the latest upstream codegen fixes — backend binding-generation hardening, Go capsule host-import aliasing, and preserving backend-aware parameter types in long function signatures — across every binding.
- **Upgraded all dependencies to their latest versions** (`task upgrade`): Rust crates (`cargo upgrade --incompatible`), per-language ecosystem dependencies (`alef update --latest`), and Zig module dependencies, with all lock files refreshed.
- Excluded the `service_http_additions.ts` HTTP-extension fragment — a class-body splice fragment, not a valid standalone TS module — from the node `oxfmt` format command in `alef.toml`, so `task alef:format` no longer fails parsing it.
- **Dropped Intel macOS (`x86_64-apple-darwin`).** Removed the Intel-mac Node binding target (`@spikard/node-darwin-x64`) via `alef.toml` `exclude_platforms = ["darwin-x64"]`, and removed the Intel-mac `build-node` matrix entry and the `macos-15-intel` Homebrew bottle from `publish.yaml`. The publish pipeline now ships Apple Silicon (arm64) macOS only.

## [0.16.0-rc.2] - 2026-06-20

### Fixed

- Regenerated all language bindings against [alef v0.25.50](https://github.com/kreuzberg-dev/alef/releases/tag/v0.25.50) and pinned the binding generator to that release. This carries the upstream codegen fix for serde-default markers in generated struct `Default` impls: fields annotated with `#[serde(default = "path")]` were emitted verbatim as `field: serde(default = "path")`, which is invalid Rust and broke the Ruby/magnus binding build (`packages/ruby/ext/spikard_rb/src/lib.rs`). The generator now falls through to the field's type-zero value (e.g. `String::new()`) when the default is an unresolved serde marker.

### Changed

- Reserved the four previously-unpublished npm platform packages (`@spikard/node-linux-arm64-gnu`, `@spikard/node-linux-x64-musl`, `@spikard/node-linux-arm64-musl`, `@spikard/node-win32-arm64-msvc`) on the registry so trusted publishing can be configured; CI publishes the real per-version artifacts from rc.2 onward.

## [0.16.0-rc.1] - 2026-06-18

### Changed

- Bumped to `0.16.0-rc.1` and regenerated all language bindings against [alef v0.25.41](https://github.com/kreuzberg-dev/alef/releases/tag/v0.25.41) (from v0.25.21). The regeneration carries several upstream codegen fixes into the bindings: PyO3 None-guards the coercion comprehension for optional `Vec<enum>` fields (no more `TypeError` when the value is `None`) and drops a redundant visitor `# type: ignore`; PHP DTO instance methods returning `Vec`/`Map` now emit an `@return array<T>` PHPDoc (PHPStan max); Swift generated noop shims drop the explicit `-> ()` and no longer emit duplicate definitions for own-block opaque types; and the curated Java PMD ruleset suppresses rules inherent to generated DTOs (`AvoidUsingHardCodedIP`, `ArrayIsStoredDirectly`, `MethodReturnsInternalArray`, `TooManyFields`, `CommentRequired`, and the rest).

### Fixed

- Pointed the `pmd` pre-commit hook at the curated `packages/java/pmd-ruleset.xml` (via `-R`) instead of PMD's built-in `quickstart.xml`, so the generated Java bindings pass PMD with the generated-DTO-inherent rules excluded.

## [0.15.6-rc.22] - 2026-06-11

### Fixed

- Regenerated against [alef v0.24.8](https://github.com/kreuzberg-dev/alef/releases/tag/v0.24.8), which bundles fixes for the CI E2E reds that have been stable since rc.10: Java `App.config(host, port)` now generated and called from the e2e harness (fixes "Harness did not become reachable at 127.0.0.1:8000"); Swift `App.config(host:port:)` bridge emitted and invoked before `app.run()` (fixes nil `URLResponse`); Go cgo `StartBackground` plumbs host/port through `Config(...)` and polls socket-bind before returning (fixes "connection refused"); Dart FRB post-build rewriter is scope-aware and no longer corrupts inherited `BaseHandler.executeSync` calls (~62 generated methods); Ruby e2e tests now emit `_req.body = ...` for multipart fixtures; NAPI base registration accepts `&JsRouteBuilder` wrapper and unwraps to the core type so napi-rs can synthesize `FromNapiValue`, with TS wrappers calling positional `this._app.route(builder, fn)` instead of `[builder]`.
- Elixir publish workflow now uploads NIF artifacts with the correct glob `spikard_nif-*.tar.gz` (was `libspikard_nif-*.tar.gz`). The `build-elixir-natives@v1` action emits the artifact without the `lib` prefix, so the previous glob never matched, leaving the GitHub release with no NIF assets. `rustler_precompiled` then 404'd on every install, surfacing as `(ArgumentError) could not load module Spikard.App due to reason :nofile` at runtime even though the Hex publish job itself succeeded.

## [0.15.6-rc.9] - 2026-05-27

### Fixed

- Resolved a `tungstenite` version skew that broke every FFI and wheel build (CI Bindings, CI E2E, Deploy Documentation, and all Publish Release build jobs). `spikard-http` pinned `tungstenite = "=0.28.0"` directly while `axum`/`axum-test` pull `tungstenite 0.29` transitively, so `testing.rs` mixed two incompatible `CloseFrame` types (`error[E0308]: expected CloseFrame, found tungstenite::protocol::CloseFrame`). The direct dependency is now `tungstenite = "0.29"`, collapsing the graph to a single version. The break surfaced only in CI because the root `Cargo.lock` is not committed, so CI re-resolves to the newest compatible transitive releases.
- `task version:set` now runs `alef scaffold` as part of the sync step, so a version bump re-emits the napi platform `optionalDependencies` in `crates/spikard-node/package.json` at the new version. Previously they lagged the prior release, which (combined with the lockfile) failed CI's pnpm install.

### Changed

- CI Node installs now honor `frozen-lockfile: false` via [kreuzberg-dev/actions v1.8.5](https://github.com/kreuzberg-dev/actions/releases/tag/v1.8.5): the napi platform `optionalDependencies` pin the under-release version, which is not yet published and therefore cannot be recorded in the lockfile.

## [0.15.6-rc.8] - 2026-05-27

### Fixed

- The generated Go `packages/go/embed_ffi.go` now declares `package spikard` (matching `binding.go`) instead of an erroneous hardcoded `package tspack`, fixed upstream in [alef v0.19.23](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.23). The file is `//go:build ignore` so `go build` was unaffected, but the foreign package name was incorrect for vendoring tooling.

### Changed

- Regenerated all bindings, e2e, scaffolding, and docs against [alef v0.19.23](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.23) (from 0.19.21), bumping the `alef.toml` pin and the alef pre-commit hook. Generation now runs with alef's own post-generation formatters so committed output matches `alef verify` hashes.

## [0.15.6-rc.7] - 2026-05-26

### Fixed

- CI E2E is now fully green across all 14 language suites. The Kotlin e2e Gradle test worker failed to fork (`Cannot abort process 'Gradle Test Executor N' because it is not in started or detached state`) because the generated `build.gradle.kts` set the test `workingDir` to an absent `test_documents/` directory and passed no `jvmArgs`; fixed in [alef v0.19.21](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.21) by guarding `workingDir` on existence and enabling `--enable-preview --enable-native-access=ALL-UNNAMED` on the Panama test fork (Kotlin e2e runs on JDK 25). The Dart and Zig e2e teardowns no longer run `pkill -f 'mock-server …'`, which matched and SIGTERM-ed their own parent `sh -c` on Linux (the command's argv contains the pattern), failing green runs.

### Changed

- Regenerated all bindings, e2e, scaffolding, and docs against [alef v0.19.21](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.21) (from 0.19.18), bumping the `alef.toml` pin and the `.pre-commit-config.yaml` alef hook. The committed Swift `RustBridgeC.h` is now a small placeholder that the `cargo build -p spikard-swift` step populates, rather than a checked-in build artifact.

## [0.15.6-rc.6] - 2026-05-26

### Changed

- Regenerated all bindings, e2e, scaffolding, and docs against [alef v0.19.18](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.18) (from 0.19.14), bumping the `alef.toml` pin and the `.pre-commit-config.yaml` alef hook to 0.19.18. 0.19.15–0.19.18 land codegen fixes: napi omits a redundant `..Default::default()` in single-field streaming requests, wasm filters `binding_excluded` fields out of input-DTO codegen, and the extractor auto-excludes fields with trait-object types.

### Fixed

- CI E2E: the fixture mock-server (and each language's native binding) is now built inside the per-language test before-hooks instead of relying on a stale runner binary, fixing `connection refused` against `localhost` across go/node/ruby/elixir/java/dart/wasm.
- CI E2E: bumped the Kotlin e2e Gradle to 9.5.1, and made the Zig e2e command self-diagnosing — it echoes the resolved `MOCK_SERVER_URL` and fails fast with the server log if the mock-server never starts.

## [0.15.6-rc.4] - 2026-05-25

### Fixed

- Ruby gem and Elixir Hex source builds now install standalone (issue [#87](https://github.com/Goldziher/spikard/issues/87), "Ruby gem does not install"). The published gem/Hex native `Cargo.toml` previously shipped both `path` and `version` deps; cargo prefers the absent `path`, so the native extension failed to build on consumers. `alef.toml` no longer overrides `vendor_mode` for Ruby/Elixir, so both use alef 0.19.9's `registry` default — `alef publish prepare` rewrites workspace path-deps to crates.io version-deps for every source-installed language (Ruby, Elixir, Python sdist, PHP).

### Changed

- Regenerated all bindings, e2e, scaffolding, and docs against [alef v0.19.9](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.9), bumping the `alef.toml` pin and the `.pre-commit-config.yaml` alef hook to 0.19.9. 0.19.9 makes the version pin self-syncing (`alef generate`/`all`/`scaffold` write `[workspace] alef_version` and the pre-commit hook `rev`), defaults the Python update/upgrade commands to `--no-install-project`, and lands the registry test-app codegen fixes below.
- Added `test_apps/` — a registry-mode verification harness (one app per language channel + a Homebrew app) generated by `alef test-apps generate`. `alef test-apps run` installs each published package from its registry and exercises it against the fixture mock-server, verifying a release end-to-end. The runner builds and shares one mock-server across all apps via `MOCK_SERVER_URL`; harnesses honor a pre-set URL instead of self-spawning. Registry coordinates corrected: the Kotlin artifact is `dev.spikard:spikard-kotlin`, the Zig/Dart published-package native-lib loaders resolve their assets by release URL / package path.
- `publish.yaml`: pinned all GitHub Actions to major versions (`gau --pin-style major`), persisted via `.gh-actions-updater.toml`.

## [0.15.6-rc.3] - 2026-05-25

### Changed

- Regenerated all bindings, e2e, and scaffolding against [alef v0.19.6](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.6), bumping the `alef.toml` pin and the `.pre-commit-config.yaml` alef hook to 0.19.6. 0.19.6 lands a batch of codegen/sync fixes so the generated tree is both formatter-clean against the pinned hooks and fully version-consistent — making several previously hand-patched items native: `version` requirements on `crates/spikard-ffi`'s internal path-deps (so `cargo publish` accepts the crate), the Elixir Hex `mix.exs` `files` list shipping `../../crates/spikard-elixir/src` (NIF `lib.rs` + `.ex` modules), de-duplicated Python `__init__.py` re-exports, `pyproject-fmt`-canonical `pyproject.toml`, the PSR-12 blank line after `<?php`, and `sync-versions` now also bumping the Kotlin `build.gradle.kts` version, the Elixir NIF `Cargo.lock`, and the `docs/reference/api-*.md` version badges.

### Fixed

- `publish.yaml`: the Hex publish now generates the RustlerPrecompiled checksum file via `kreuzberg-dev/actions/generate-elixir-checksums@v1` before `build-elixir-hex@v1`. `mix.exs` lists `checksum-*.exs` in its package `files`, so `mix hex.build` failed at rc.2 with `Missing files: checksum-*.exs`. The step downloads the per-platform NIF tarballs from the GitHub Release, so `publish-hex` is now gated on a real tag release (`is_tag == 'true'`) and on `upload-release-assets` succeeding.
- `publish.yaml`: widened the `upload-release-assets` NIF glob from `libspikard_nif-*.so.tar.gz` to `libspikard_nif-*.tar.gz` so the macOS `.dylib` and Windows `.dll` tarballs are attached to the Release (previously only the four Linux `.so` assets were uploaded, which would have starved the checksum step).
- `publish.yaml`: removed the self-defeating `swift_exists`/`zig_exists` registry-existence gate on `publish-swift`/`publish-zig`. Swift and Zig have no central registry, so `check-registry` falls back to a GitHub release-tag lookup — which the `prepare` job's draft Release always satisfies, so both jobs always skipped. They now gate only on the release being requested and the build succeeding, and rely on each action's own `dry-run` handling for idempotency.

## [0.15.6-rc.2] - 2026-05-24

### Fixed

- `crates/spikard-ffi/Cargo.toml`: added `version` requirements to the internal `spikard-core`, `spikard-graphql`, and `spikard-http` deps (they were path-only). `cargo publish` rejects path-only deps ("all dependencies must have a version requirement specified when publishing"), which broke crates.io publishing of `spikard-ffi` — a regression latent since the alef 0.18.1 regen, first hit when 0.15.6-rc.1 became the first release to publish crates since 0.15.4. The other six crates published at rc.1 before `spikard-ffi` failed; rc.2 republishes the full set.
- `crates/spikard-py/src/pyproject.toml`: bumped the `[project]` version to the PEP 440-normalized `0.15.6rc2` to match the generated `packages/python/pyproject.toml`. The alef Python source template's literal version is not bumped by `alef sync-versions` and must use the normalized (not canonical `-rc.N`) form, so `alef validate versions` failed on the real (`is_tag=true`) release path that runs the check.
- Commit the Elixir NIF crate's `packages/elixir/native/spikard_nif/Cargo.lock` (added a `.gitignore` exception, matching the Ruby ext). `mix.exs` lists it in the Hex package `files`, so `mix hex.build` failed when it was absent in CI.

### Changed

- Regenerated all bindings/e2e against [alef v0.19.4](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.4): the Dart and Zig e2e harnesses now spawn the mock server (fixing their `localhost:8080` connection-refused failures), and `alef validate versions` PEP 440-normalizes both sides of the Python pyproject check. Bumped the `.pre-commit-config.yaml` alef hook and `alef.toml` pin to `0.19.4`.
- `publish.yaml`: the Hex publish now runs `kreuzberg-dev/actions/build-elixir-hex@v1` before `publish-hex`, rewriting the NIF crate's workspace path-deps to registry version-deps so the published Hex source tarball compiles standalone on consumers without a precompiled NIF (the Hex analog of the Python sdist / Ruby gem dep rewrite). Skipped on dry-runs.
- `publish.yaml`: Homebrew now builds **real** bottles via `homebrew-build-bottles@v1` + `homebrew-merge-bottles@v1` (macOS `arm64_sequoia`/`sequoia` + Linux `x86_64_linux`/`arm64_linux`, with `install-homebrew-linux@v1` on Linux), replacing the synthetic `build-homebrew-bottle@v1`. The formula source URL/SHA is updated by `scripts/publish/update-homebrew-formula.sh`, then bottles are built (`brew install --build-bottle`) and the bottle DSL is merged into the tap formula. Matches the sibling repos (html-to-markdown, tree-sitter-language-pack, kreuzberg).

### Notes

- 0.15.6-rc.1 published partially (PyPI, npm, NuGet, Kotlin, Maven, Packagist, and six of seven crates) before `spikard-ffi` failed; rc.2 is the first complete 0.15.6 release candidate.

## [0.15.6-rc.1] - 2026-05-24

### Fixed

- Regenerated all polyglot bindings against [alef v0.19.2](https://github.com/kreuzberg-dev/alef/releases/tag/v0.19.2). The Swift `packages/swift/rust/Cargo.toml` now emits `version` requirements on the internal `spikard-{core,graphql,http}` path-deps, so the bridge crate resolves when the Swift package is built from a tag; the Swift bridge surface (`RustBridgeC.h` / `Spikard.swift`) expands to match the current core API.

### Added

- Alef-scaffolded `.gitattributes` marking generated trees (`crates/spikard-{ffi,node,php,py,wasm}`, `packages/*`, `e2e/`) as `linguist-generated` so GitHub language stats and diffs collapse them.

### Changed

- `publish.yaml`: source-build jobs (Python sdist, Ruby gem, PHP extension, Elixir NIF) now skip the `--require-registry` path-dep → registry-dep rewrite on dry-runs and build via workspace path-deps instead. The rewrite resolves the in-flight version against crates.io, which doesn't exist until a real release publishes the core crates, so dry-runs previously failed at `cargo generate-lockfile`. Real releases are unaffected (the rewrite still runs).

## [0.15.5] - 2026-05-21

### Changed

- Split pub.dev publish into a dedicated `publish-pubdev.yaml` workflow triggered by `push: tags: v*`. pub.dev OIDC trusted publishing rejects tokens from `release` events; the new workflow produces an accepted token.

## [0.15.4] - 2026-05-21

### Fixed

- `crates/spikard-ffi/Cargo.toml`: Restored workspace inheritance (`version.workspace = true`, `license.workspace = true`, `repository.workspace = true`, and `spikard{,-core,-graphql,-http} = { workspace = true }`). The alef v0.17.17 regen in v0.15.3 reverted these back to path-only deps and literal package metadata, which broke `cargo publish` for `spikard-ffi` (`all dependencies must have a version requirement specified when publishing. dependency \`spikard\` does not specify a version`). 6 of 7 crates published at v0.15.3; this release republishes all seven (existing 0.15.3 versions are immutable, so the registry now carries both 0.15.3 and 0.15.4 for the six that already shipped). alef itself has no per-crate dependency-style override yet, but on this manifest alef leaves an existing `workspace = true` declaration alone — the v0.15.3 regression was specifically because the previous regen rewrote a literal-versioned manifest, not because alef actively prefers path-only.

## [0.15.3] - 2026-05-21

### Fixed

- Regenerated all polyglot bindings against [alef v0.17.17](https://github.com/kreuzberg-dev/alef/releases/tag/v0.17.17). The Elixir `mix.exs` `files:` list is now correctly emitted as `~w(.formatter.exs mix.exs README* native ../../crates/spikard-elixir/src/*.ex)` — no `lib/` (the directory never exists for spikard; the NIF source lives in `crates/spikard-elixir/src/`) and no `checksum-*.exs` (no `rustler_precompiled` upload step is scaffolded). v0.15.2 claimed this fix but the alef v0.17.15 ship that release pinned to was incomplete; v0.17.17 is the first release where regen actually produces the correct list, unblocking `mix hex.publish`.
- Picks up the alef v0.17.17 de-hardcoding sweep: codegen no longer carries literal consumer-repo names (`spikard`, `kreuzberg`, `liter-llm`, `html-to-markdown`, `tree-sitter-language-pack`, `kreuzcrawl`) in production source paths. spikard regen is unaffected in surface behavior; the change just makes alef a fully generic generator.
- Swift Rust bridge: `serde_json::from_str(&s).unwrap_or(Value::String(s))` replaced with `unwrap_or_else(|_| Value::String(s))` across four config builders. The eagerly-evaluated form would move `s` before the fallback could read it; the lazy form keeps the original raw string available when JSON parsing fails (e.g. for plain identifiers like `tts-1`).

### Changed

- `Taskfile.yaml`: `task upgrade` guards the optional `gh-actions-updater` call with `command -v` so missing binaries print a single skip line instead of an "executable file not found" error.
- `.pre-commit-config.yaml`: `ai-rulez` v4.1.6 → v4.2.1, `kreuzberg-dev/pre-commit-hooks` v1.1.12 → v1.1.17, `kreuzberg-dev/alef` v0.17.15 → v0.17.17.

## [0.15.2] - 2026-05-21

### Added

- `spikard-ffi` added to the crates.io publish list in `publish.yaml`. The internal FFI crate now ships alongside the other six (`spikard`, `spikard-core`, `spikard-http`, `spikard-graphql`, `spikard-codegen`, `spikard-cli`). `crates/spikard-ffi/Cargo.toml` switched to workspace inheritance for `version`, `license`, and `repository`, and the internal `spikard*` deps now resolve via `workspace = true` so future bumps stay in sync.

### Fixed

- Regenerated all polyglot bindings against [alef v0.17.15](https://github.com/kreuzberg-dev/alef/releases/tag/v0.17.15). Picks up the Elixir `mix.exs` packaging fix — emitted `files: ~w(…)` no longer lists `lib/` (the directory never exists; Elixir module lives in `crates/spikard-elixir/src/`) or `checksum-*.exs` (no `rustler_precompiled` upload step is scaffolded), unblocking `mix hex.publish`.
- `publish.yaml`: Pass `nuget-user: nhirschfeld` to the `publish-nuget` step so the OIDC token exchange with nuget.org includes the package owner's profile name (required by the `/api/v2/token` protocol).
- Three protocol bugs in `kreuzberg-dev/actions@v1` shipped alongside this release: `publish-nuget` OIDC exchange now hits `/api/v2/token` with audience `https://www.nuget.org` and body `{username, tokenType: "ApiKey"}` (matches the official `NuGet/login@v1`); `publish-rubygems` falls back to `BUNDLE_GEM__PUSH_KEY` when the caller's step-level `GEM_HOST_API_KEY` shadows the OIDC-exported value with an empty secret; `publish-maven` imports `MAVEN_GPG_PRIVATE_KEY` into the keyring (accepts armored or base64) before invoking `mvn deploy`; `publish-maven-gradle` accepts base64-encoded GPG keys; `finalize-release` retries the release lookup 6× to absorb GH API propagation race.

## [0.15.1] - 2026-05-21

### Fixed

- `publish.yaml`: Build and upload Homebrew bottles before invoking `publish-homebrew`. The previous job pointed `bottles-dir` at the `cli-assets` artifact (source tarball only) and the publish step aborted with `No bottle artifacts found matching spikard-*.bottle.tar.gz`. Replaced with the canonical 3-job pattern: `check-homebrew` → `homebrew-bottles` (matrix across `macos-latest`/`macos-15-intel`/`ubuntu-latest`/`ubuntu-24.04-arm`) → `upload-homebrew-bottles` → `publish-homebrew`. Bottles now cover macOS arm64, macOS x86_64, Linux x86_64, and Linux arm64. Publish step now uses `HOMEBREW_TOKEN` to push across-repo to `Goldziher/homebrew-tap`.
- `publish.yaml`: Use the existing `CENTRAL_USERNAME` / `CENTRAL_PASSWORD` / `GPG_PRIVATE_KEY` / `GPG_PASSPHRASE` repo secrets for the Maven Central publish job (the workflow previously referenced `MAVEN_*` secret names that don't exist in this repo).
- Regenerated all polyglot bindings against [alef v0.17.14](https://github.com/kreuzberg-dev/alef/releases/tag/v0.17.14). Picks up the napi `package.json` `repository` field fix (unblocks npm provenance for `@spikard/node`) and the C# error-enum dedupe fix (prevents corrupt regen for overlapping variant names like `ValidationError` / `DepthLimitExceeded` / `ComplexityLimitExceeded` spread across the `GraphQLError` and `SchemaError` enums).
- Shared `kreuzberg-dev/actions@v1` upgrades: `publish-hex` now runs `mix deps.get` before `mix hex.publish`; `publish-pypi` switched from `pypa/gh-action-pypi-publish` (which failed with `ghcr.io: denied` when invoked from a composite) to `uv publish --trusted-publishing automatic`; `publish-npm` strips empty `NODE_AUTH_TOKEN` + `.npmrc` `_authToken=` lines so npm CLI v11 OIDC fallback engages; `publish-rubygems` invokes `rubygems/configure-rubygems-credentials` when `GEM_HOST_API_KEY` is empty.

## [0.15.0] - 2026-05-20

### Added

- **SQL → HTTP handler codegen** (`spikard generate sql`). Consumes SQL files annotated with `@http GET /path`, `@http_auth bearer:jwt`, `@http_param email body`, etc. and emits route metadata, an OpenAPI 3.1 spec, and a per-language sidecar describing how to call into scythe-generated query functions. Built on `scythe-core` 0.7's generic custom-annotation IR; HTTP vocabulary lives entirely in spikard so scythe stays library-agnostic. See [`docs/guides/sql-codegen.md`](docs/guides/sql-codegen.md).
- `spikard-graphql::GraphQLError::is_transient` and `::error_type` exposed as public `#[must_use] const fn` so language bindings can surface retryability and error-type identifiers alongside the human-readable message.
- Root `README.md` — project landing page with badges, language support matrix, quick-start examples, architecture sketch, and links to per-binding READMEs.

### Changed

- `scythe-core` dependency switched from path to crates.io version `0.7` so the workspace builds against published artifacts.
- `tower-http` bumped to 0.6.11 via `cargo upgrade --incompatible`.

### Changed

- Cleaned Alef binding/e2e test commands to run real generated Node e2e tests, avoid duplicate Java/C# e2e builds, suppress local NuGet audit network warnings, and keep no-test harness backends quiet.

### Fixed

- Marked internal runtime/cache fields as Alef-skipped so generated bindings no longer expose non-bridgeable implementation details.

## [0.14.0] - 2026-04-22

### Added

- **Alef-generated polyglot bindings**: All language bindings (Python, TypeScript, Ruby, PHP, Elixir) are now generated by [alef](https://github.com/kreuzberg-dev/alef) from the Rust API surface. 34 public types, 4 functions, 4 enums are extracted and bound automatically.
- **HTTP fixture-driven e2e tests**: 410 HTTP fixtures converted to alef format across 24 categories. 135 test files generated across 5 languages.
- **CI alef verification**: Added `alef-verify` job and pre-commit hook to catch stale generated bindings.
- **Taskfile alef integration**: Added `alef:generate`, `alef:verify`, `alef:extract`, `alef:scaffold`, `alef:sync` tasks.
- **Derives for binding generation**: Added `Serialize`, `Deserialize`, `Clone`, `Default` derives to 25+ public types for alef extraction compatibility.
- **`From<Method>` for http::method::Method**: Enables `spikard_core::Method` to convert to the `http` crate's `Method` type.

### Changed

- **Documentation toolchain**: Migrated from mkdocs + mike + mkdocstrings to zensical + alef docs.
- **Test apps**: Replaced hand-written `tests/test_apps/` with alef-generated `test_apps/` using registry mode.
- **Internal module visibility**: Moved internal modules behind `pub(crate)` in spikard-core and spikard-http.
- **Public API surface**: Restored spikard facade to original public API. Bindings import directly from source crates via `extra_dependencies`.

### Removed

- **Hand-written binding code**: ~315K lines of hand-written bindings, shared FFI layer, and language packages replaced by alef-generated equivalents.
- **Benchmark harness**: `tools/benchmark-harness/` and all 18 third-party framework benchmark apps.
- **Legacy tooling**: `tools/test-generator/`, `tools/app-generator/`, `scripts/sync_versions.py`, `scripts/generate_readme.py`, debug modules, and 13 dead functions.
- **mkdocs**: Replaced by zensical.

## [0.13.0] - 2026-03-19

### Added

- **CLI-equivalent MCP server**: Added `spikard mcp` with typed tools for project initialization, OpenAPI/AsyncAPI/OpenRPC/GraphQL/Protobuf code generation, AsyncAPI testing helpers, schema validation, and feature discovery.
- **First-class Elixir codegen and runtime support**: Added Elixir project scaffolding plus Elixir OpenAPI, OpenRPC/JSON-RPC, GraphQL, Protobuf/gRPC, and AsyncAPI generation, along with a real Elixir gRPC runtime path for unary and streaming services.
- **Full AsyncAPI test-app parity**: Added Rust and Elixir AsyncAPI test-app and bundle generation so fixtures, handlers, test apps, and bundled outputs now cover Python, TypeScript, Rust, Ruby, PHP, and Elixir.
- **Documentation snippet validation**: Added the `snippet-runner` workspace tool and documentation snippet validation commands, enabling syntax-level validation of polyglot docs examples.

### Changed

- **`spikard init` now creates real starter projects**: Initialization now produces idiomatic, runnable project layouts for every binding. Python uses `pyproject.toml` with `uv`, TypeScript uses `package.json` + `tsconfig.json` + `src/`, Rust uses a valid Cargo app scaffold, Ruby and PHP include runnable server entrypoints, and Elixir now generates a proper Mix application structure.
- **Code generation is now validator-backed across bindings**: The CLI codegen path now enforces syntax/type/lint validation for generated output and has been hardened across all supported schema families: OpenAPI 3.1, AsyncAPI, OpenRPC/JSON-RPC, GraphQL, and Protobuf/gRPC.
- **Generated output is more idiomatic across languages**: Generated Rust, Python, TypeScript, Ruby, PHP, and Elixir code now uses stronger schema-derived typing, cleaner naming, binding-appropriate project structure, and lint-/format-clean defaults out of the box.
- **README maintenance is template-driven**: The root README and package/crate READMEs are now generated from shared templates, keeping CLI/MCP/codegen surface documentation aligned across the repo.

### Fixed

- **Cross-binding codegen parity gaps**: Closed numerous real generation issues across OpenAPI, OpenRPC, GraphQL, Protobuf, and AsyncAPI, including nested object typing, enum handling, semantic date/UUID types, inline model promotion, streaming service scaffolding, and generated file composition for `all` targets.
- **MCP/CLI parity and defaults**: MCP tool defaults now match CLI defaults for init and core codegen commands, and the MCP surface is now covered by parity tests plus live stdio round-trip smoke tests.
- **gRPC runtime behavior across bindings**: Fixed gRPC registration, wire framing, request compression, stream termination, status propagation, mixed-mode service handling, and helper/status normalization across the shared runtime and Node, Python, Ruby, PHP, and Elixir bindings.
- **Binding startup/runtime correctness**: Fixed Python auto-reload, async startup, upload-file async I/O, Python 3.14 loop handling, Node/Ruby startup API cleanup, lifecycle hook wiring in PHP and generated Ruby apps, route metadata preservation, and DI error handling.
- **Docs and install guidance**: Corrected installation, runtime, and codegen docs to match the shipped surface, including wheel/prebuilt guidance, AsyncAPI 3 support, OpenRPC support, GraphQL introspection JSON support, Protobuf include paths, and current startup/config APIs.

## [0.12.0] - 2026-02-28

### Added

- **Elixir benchmark apps**: Added 3 Elixir benchmark applications to the benchmark harness — spikard-elixir, plug-bandit (Plug + Bandit), and phoenix (Phoenix API-only) — bringing the total to 21 benchmarked frameworks.
- **Benchmark Taskfile integration**: New `bench:update:elixir`, `bench:build:elixir`, `bench:run:spikard-elixir`, `bench:run:plug-bandit`, and `bench:run:phoenix` tasks.
- **GraphQL testing parity across bindings**: Unified GraphQL testing interface across Python, Node.js, Ruby, PHP, and Elixir with dedicated helper methods for queries, mutations, and subscriptions.
- **Elixir test client**: New `Spikard.TestClient` module with full GraphQL helper parity matching other bindings.
- **PHP JsonRpcConfig tests**: Comprehensive test coverage for `JsonRpcConfig` and `JsonRpcConfigBuilder` classes.
- **Python type stubs**: Shipped `_spikard.pyi` in wheels for IDE/type-checker support (mypy, pyright, Pylance).

### Fixed

- **axum-test v19 API migration**: Updated `spikard-rb` and `spikard-node` test clients after `TestServer::new()` stopped returning `Result` in axum-test v19.
- **gRPC test fixture streaming detection**: Fixed incorrect routing of unary RPCs through the bidirectional streaming path in Python and PHP gRPC fixture tests.
- **Python lint compliance**: Resolved ruff PYI021 (docstrings in stubs), PYI044 (`__future__` annotations in stubs), and RUF022 (unsorted `__all__`) in `_spikard.pyi`.
- **Biome lint/format**: Fixed import ordering and unused imports in Node.js examples and test apps.
- **PHP coverage threshold**: Brought PHP test coverage above the 85% CI gate.
- **CI pipeline stability**: All 6 CI workflows (Rust, Python, Node, Ruby, PHP, Validate) now pass on main.

### Changed

- **Dependency updates**: Updated workspace dependencies including jsonschema 0.42→0.43, maturin 1.12.4→1.12.5, and refreshed lock files across all ecosystems.
- **CI actions**: Bumped `actions/upload-artifact` to v7, `actions/download-artifact` to v8, `dawidd6/action-download-artifact` to v16.
- **Pre-commit alignment**: Aligned `.pre-commit-config.yaml` with latest hook versions (shfmt, cargo-deny, cargo-machete, mypy mirrors).
- **Release publishing**: Added idempotent publish checks across all package registries.

## [0.11.0] - 2026-02-16

### Added

- **Elixir bindings (first release)**: Introduced official Elixir support via Rustler NIF bindings, including typed Elixir-facing APIs, tuple-based error semantics (`{:ok, value}` / `{:error, reason}`), and ExUnit coverage for binding behavior.

### Changed

- **Version synchronization for release**: Bumped the workspace to `0.11.0` and synchronized package manifests across supported ecosystems for the Elixir release.

## [0.10.2] - 2026-02-03

### Fixed

- **Ruby gem packaging**: Fixed `vendor-crates.sh` to patch `ext/spikard_rb/Cargo.toml` path from workspace-relative (`../../../../crates/spikard-rb`) to vendored (`../../vendor/crates/spikard-rb`). This was causing the published gem to fail installation with "failed to load manifest for dependency `spikard-rb`".

## [0.10.1] - 2026-02-02

### Performance

- **Static response fast-path with HashMap router**: Added optimized routing path for all bindings, reducing dispatch overhead for static routes.
- **Reduced per-request allocations across HTTP pipeline**: Minimized allocations in the core HTTP pipeline and all language bindings.
- **Sync benchmark handlers**: Converted benchmark handlers from async to sync where unnecessary, improving benchmark accuracy.

### Fixed

- **Python API**: Critical fixes to align Python bindings with new API surface; resolved mypy errors in SSE and testing modules.
- **Python TestClient**: Added cookies support to TestClient.
- **Node.js bindings**: Fixed build configuration and tsx dependency for benchmark app.
- **Ruby bindings**: Stabilized lockfile for CI.
- **Linting**: Applied ruff and biome auto-fixes across Python and TypeScript.

### Documentation

- **Comprehensive docs audit**: Deleted orphaned files, consolidated duplicates, expanded all binding docs (Python, TypeScript, Ruby, PHP) with full API coverage.
- **New GraphQL guide**: Added complete user guide with multi-language examples.
- **Navigation cleanup**: Added 10 missing pages to mkdocs nav, fixed 15+ broken internal links.
- **Removed WASM references**: Cleaned all user-facing docs of stale WASM mentions.
- **Benchmark results**: Updated benchmark results and added performance comparison tables to all README files.

## [0.10.0] - 2026-01-30

### Removed

- **WASM bindings**: The `spikard-wasm` crate has been removed from the workspace. WASM support will return in a future release targeting WASIp3 HTTP components.

### Fixed

- **Node.js bindings**: Resolved JSON deserialization regression in Node.js bindings.
- **Ruby bindings**: Fixed lifecycle hooks implementation and improved test coverage.

### Changed

- **Dependencies**: Updated across all ecosystems (Rust, Python, Node.js, Ruby, PHP).

## [0.9.2] - 2026-01-22

### Performance

- **Arc::try_unwrap Pattern Across All Bindings**: Eliminates unnecessary clones when Arc has unique ownership
  - Applied to Python, Ruby, PHP, and Node.js bindings for all RequestData fields
  - 30-40% reduction in FFI conversion overhead measured in Python bindings
  - Static singletons for empty collections in request_extraction.rs (shared Arc instances)
  - OnceLock caching optimizations in Python handler_request.rs (eliminated double-clone patterns)

### Changed

- **BREAKING: RequestData Value Fields Arc-Wrapped** (Phase 2 Performance Optimization)
  - `query_params: Value` → `query_params: Arc<Value>` reduces per-request clones from 24-30 to 0-6
  - `body: Value` → `body: Arc<Value>` enables zero-copy when refcount is 1 via Arc::try_unwrap
  - `validated_params: Option<Value>` → `validated_params: Option<Arc<Value>>` maintains consistency
  - All RequestData construction sites updated across spikard-http crate
  - Test helpers and fixtures updated to wrap Value fields in Arc::new()
  - This is a pre-1.0 experimental breaking change; language bindings updated in this release

### Fixed

- Ruby handler: Eliminated double-clone in validated_params handling (line 274)
- Ruby handler: Fixed raw body clone by using serde_json::from_slice directly
- PHP response: Changed with_cookies to use &mut self (PHP heap-allocated object constraint)
- All binding tests: Updated to match Arc-wrapped RequestData struct changes
- Clippy lints: Fixed ptr_cast_constness and unnecessary_option_map_or_else warnings

## [0.9.1] - 2026-01-12

### Fixed

- Added skill descriptions to AI-Rulez metadata so Codex skill YAML satisfies the required `description` field.

## [0.9.0] - 2026-01-10

### Added

- **Ruby gRPC Streaming Handlers**: Full implementation of all 4 streaming modes for Ruby bindings
  - RubyGrpcRequest/RubyGrpcResponse wrapper types for Ruby FFI
  - RubyGrpcHandler implementing GrpcHandler trait with unary, server, client, and bidirectional streaming
  - DOS protection limits (payload size, metadata entries/size, stream message count, total bytes)
  - Handler timeout (30 seconds) to prevent hung handlers
  - SAFETY-documented unsafe blocks for Ruby GVL handling
  - Error message sanitization (log full errors, return generic messages to clients)
  - Magnus Ruby FFI integration with Opaque<Value> for proper GVL management

- **PHP gRPC Streaming Handlers**: Full implementation of all 4 streaming modes for PHP bindings
  - PhpGrpcRequest/PhpGrpcResponse wrapper types for PHP FFI
  - PhpGrpcHandler implementing GrpcHandler trait
  - DOS protection and timeout handling matching Ruby implementation

- **gRPC Streaming Fixture Integration** (Phases 1-4): Complete end-to-end fixture infrastructure for all 4 streaming modes
  - 30+ JSON fixture files covering Unary, ServerStreaming, ClientStreaming, and BidirectionalStreaming modes
  - Schema validation with semantic cross-reference checks (`testing_data/grpc/schema_definitions.json`)
  - Fixture validation script (`scripts/validate_fixtures.py`) with comprehensive error reporting
  - Cross-language parity tests verifying identical behavior across all 5 languages
  - Metadata and timeout support in all gRPC clients (Python, TypeScript, Ruby, PHP, Rust)
  - Stream generators for large fixture tests (sequential, random, timestamp-based patterns)
  - Helper functions eliminating test duplication across languages
  - CI workflow (`ci-grpc-fixtures.yaml`) for automated gRPC fixture validation

- **gRPC Fixture Testing Suite** (120+ cross-language tests):
  - Python: 30+ parametrized pytest tests with fixture loading, 80%+ code coverage
  - TypeScript: 30+ vitest tests with metadata support and stream assertions
  - Ruby: 30+ RSpec tests with block-based connection management and cleanup
  - PHP: 30+ PHPUnit tests with PSR-12 compliance and 85%+ coverage
  - All tests use shared fixture files for consistent validation across ecosystems

- **gRPC server streaming support**: Full server streaming RPC implementation
  - Added `RpcMode` enum for declaring handler capabilities (Unary, ServerStreaming, ClientStreaming, BidirectionalStreaming)
  - Added `call_server_stream()` trait method to `GrpcHandler` for streaming implementations
  - Added `StreamingResponse` type with optional trailers field for response metadata after stream completion
  - GrpcRegistry now stores (handler, RpcMode) tuples for proper request routing
  - Streaming utilities: `message_stream_from_vec()`, `empty_message_stream()`, `single_message_stream()`, `error_stream()` helpers

### Changed

- **GrpcHandler trait breaking changes** (semver major):
  - Removed `supports_streaming_requests()` method (replaced by `rpc_mode()`)
  - Removed `supports_streaming_responses()` method (replaced by `rpc_mode()`)
  - Added `rpc_mode() -> RpcMode` method with default implementation returning `RpcMode::Unary`
  - Added `call_server_stream()` method with UNIMPLEMENTED default for backward compatibility
  - GrpcRegistry registration now requires RpcMode parameter: `registry.register(handler, rpc_mode)`

### Migration Guide

For existing unary handlers:

```rust
// Before
if !handler.supports_streaming_requests() {
    // route to unary
}

// After
match handler.rpc_mode() {
    RpcMode::Unary => { /* unary routing */ }
    RpcMode::ServerStreaming => { /* server streaming routing */ }
    _ => { /* other modes */ }
}
```

For implementing server streaming:

```rust
fn rpc_mode(&self) -> RpcMode {
    RpcMode::ServerStreaming
}

fn call_server_stream(
    &self,
    request: GrpcRequestData,
) -> Pin<Box<dyn Future<Output = Result<MessageStream, tonic::Status>> + Send>> {
    Box::pin(async {
        // Create and return message stream
    })
}
```

- **gRPC Client Streaming Support**: Full implementation of gRPC client streaming mode
  - `call_client_stream()` trait method for handlers receiving message streams
  - `StreamingRequest` type containing service/method names, message stream, and metadata
  - HTTP/2 gRPC frame parsing with per-message size validation
  - Smart routing dispatches ClientStreaming mode to appropriate handler
  - Frame parser enforces `max_message_size` on each message in stream (not total body)
  - Helper utilities: `parse_grpc_client_stream()` for frame parsing with validation

### Security

- **Per-message size enforcement**: Client streaming now validates each gRPC frame against `max_message_size`, preventing resource exhaustion from large individual messages in multi-message streams
- **Stream resource limits**: Handlers can return early errors without consuming entire stream, preventing memory buildup

### Migration Guide - Client Streaming

To implement a client streaming handler:

```rust
use futures_util::StreamExt;

impl GrpcHandler for MyHandler {
    fn rpc_mode(&self) -> RpcMode {
        RpcMode::ClientStreaming
    }

    fn call_client_stream(
        &self,
        request: StreamingRequest,
    ) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
        Box::pin(async move {
            let mut stream = request.message_stream;
            let mut total = 0;

            // Consume stream message-by-message
            while let Some(msg_result) = stream.next().await {
                match msg_result {
                    Ok(message) => {
                        // Process message (size already validated)
                        total += decode_number(&message);
                    }
                    Err(status) => {
                        // Stream error (e.g., size limit exceeded)
                        return Err(status);
                    }
                }
            }

            Ok(GrpcResponseData {
                payload: encode_result(total),
                metadata: MetadataMap::new(),
            })
        })
    }
}

// Register with RpcMode::ClientStreaming
registry.register("mypackage.MyService", Arc::new(MyHandler), RpcMode::ClientStreaming);
```

- **gRPC Bidirectional Streaming Support**: Full implementation of gRPC bidirectional streaming mode
  - `call_bidi_stream()` trait method for handlers with full-duplex message streams
  - Full-duplex communication: both client and server send streams of messages concurrently
  - Independent request and response streams with proper backpressure handling
  - Smart routing dispatches BidirectionalStreaming mode to appropriate handler
  - Reuses HTTP/2 frame parser with per-message size validation from client streaming
  - Supports chat, collaborative editing, and real-time bidirectional data flows

### Migration Guide - Bidirectional Streaming

To implement a bidirectional streaming handler:

```rust
use futures_util::StreamExt;

impl GrpcHandler for MyHandler {
    fn rpc_mode(&self) -> RpcMode {
        RpcMode::BidirectionalStreaming
    }

    fn call_bidi_stream(
        &self,
        request: StreamingRequest,
    ) -> Pin<Box<dyn Future<Output = Result<MessageStream, Status>> + Send>> {
        Box::pin(async move {
            let request_stream = request.message_stream;

            // Echo each message back as it arrives
            let response_stream = request_stream.map(|msg_result| {
                match msg_result {
                    Ok(msg) => Ok(msg), // Echo back
                    Err(e) => Err(e),
                }
            });

            Ok(Box::pin(response_stream) as MessageStream)
        })
    }
}

// Register with RpcMode::BidirectionalStreaming
registry.register("mypackage.ChatService", Arc::new(MyHandler), RpcMode::BidirectionalStreaming);
```

**Advanced pattern with async processing**:

```rust
fn call_bidi_stream(
    &self,
    request: StreamingRequest,
) -> Pin<Box<dyn Future<Output = Result<MessageStream, Status>> + Send>> {
    Box::pin(async move {
        let mut request_stream = request.message_stream;
        let (tx, rx) = tokio::sync::mpsc::channel(100);

        // Spawn task to process incoming messages asynchronously
        tokio::spawn(async move {
            while let Some(msg_result) = request_stream.next().await {
                match msg_result {
                    Ok(msg) => {
                        let response = process_message(msg);
                        let _ = tx.send(Ok(response)).await;
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e)).await;
                        break;
                    }
                }
            }
        });

        // Convert mpsc receiver to MessageStream
        let stream = tokio_stream::wrappers::ReceiverStream::new(rx);
        Ok(Box::pin(stream) as MessageStream)
    })
}
```

## [0.8.3] - 2026-01-05

### Fixed

- **Workspace lints**: Added proper workspace lints configuration to eliminate unexpected `tarpaulin_include` cfg condition errors across all crates
- **Clippy warnings**: Resolved 500+ clippy warnings in core crates (spikard, spikard-core, spikard-codegen, benchmark-harness, spikard-bindings-shared) to maintain zero-warning policy
- **Language binding lifetime parameters**: Fixed lifetime parameter errors in all language binding crates (Python/PyO3, TypeScript/NAPI-RS, Ruby/Magnus, PHP/ext-php-rs, WASM/wasm-bindgen)
- **FFI binding crates**: Added comprehensive clippy allow attributes for FFI-specific crates to suppress intentional FFI-related warnings
- **Ruby vendoring**: Updated vendoring script to preserve workspace lints configuration during gem dependency vendoring
- **Code formatting**: Fixed formatting inconsistencies across all binding crates to comply with project standards

## [0.8.2] - 2026-01-02

### Fixed

- **Homebrew bottles**: Fixed bottle directory structure to include formula name and version path, resolving installation failures

## [0.8.1] - 2026-01-01

### Added

- **Homebrew bottles**: Pre-built binaries for macOS arm64 (Sonoma, Sequoia) for faster `brew install`/`upgrade`

### Fixed

- **Homebrew formula**: Fixed missing SHA256 checksum that was causing installation failures

## [0.8.0] - 2025-12-31

### Added

- **gRPC/Protobuf Support**: Full gRPC server implementation with code generation
  - Supports all 5 languages: Python, TypeScript, Ruby, PHP, Rust
  - Complete proto3 schema parsing and type generation
  - All 17 gRPC status codes with proper error handling
  - Unary RPC support (streaming modes planned for future releases)
  - FFI bindings for all language runtimes using Tonic
  - Comprehensive test coverage (672+ tests across all layers)
  - Complete documentation suite with 9 guides and 3 ADRs

- **Documentation Enhancements**: Complete documentation transformation
  - Created 239 reusable code snippets across 5 languages
  - Added comprehensive testing guide with all languages
  - Added troubleshooting and code generation guides
  - Refactored all major guides with snippet extraction (77% line reduction)
  - Achieved full language parity (Python, TypeScript, Ruby, PHP, Rust) in all guides
  - Added 9 gRPC-specific guides with complete examples
  - Split init command into quickstart and reference documentation

## [0.7.5] - 2025-12-31

### Fixed

- **Ruby bindings**: Avoid double-defining `StreamingResponse` to eliminate runtime redefinition warnings.
- **Release automation**: Use Packagist username + token when triggering refreshes and skip gracefully if missing.
- **Test apps**: Use registry-only pnpm installs, add uv fallback to pip, and validate npm/Packagist endpoints correctly.

## [0.7.4] - 2025-12-31

### Fixed

- **Ruby TestClient**: Always execute handler calls under the GVL so Ruby VM access is valid when invoked from Rust threads.

## [0.7.3] - 2025-12-31

### Fixed

- **Ruby gem vendoring**: Align tower-http features, tracing-subscriber env-filter, and tower-governor version so native builds match the workspace.
- **Cloudflare test generator**: Keep workers-types version aligned with the lockfile to avoid frozen install failures.

## [0.7.2] - 2025-12-30

### Fixed

- **Ruby vendoring**: Avoid rewriting `spikard-http` as `http` so the Ruby gem builds against the vendored crates.

## [0.7.1] - 2025-12-30

### Fixed

- **WASM test client**: Load bundled WASM bindings from the package dist output so published builds work in tests.

## [0.7.0] - 2025-12-30

### Added

- **GraphQL code generation**: Full support for generating typed GraphQL server code from schema files
  - Supports all 5 languages: Python, TypeScript, Ruby, PHP, Rust
  - Generates three output types: types, resolvers, and schema
  - Type-safe resolver signatures with proper parent/context/info parameters
  - Automatic RBS type definitions for Ruby
  - Strict type checking compliance (no `Any` types in Python, TypeScript)
  - Quality validation with mypy, TypeScript compiler, Steep, PHPStan
  - SDL schema reconstruction for runtime validation

- **`spikard init` command**: Project scaffolding for new Spikard projects
  - Supports all 5 languages: Python, TypeScript, Ruby, PHP, Rust
  - Language-specific project structure generation
  - Automatic dependency initialization (pip, npm/pnpm, gem, composer, cargo)
  - Example handler files following language-specific patterns
  - Optional schema file integration for code generation

- **Quality validation framework**: Automated validation of generated code
  - Language-specific syntax validation
  - Type checking integration (mypy, TypeScript, Steep, PHPStan)
  - Linting with native tools (Ruff, Biome, Rubocop, PHP-CS-Fixer)
  - Structured validation reports with detailed error messages

### Changed

- **Code generation architecture refactored**: All generators now use shared utilities
  - Centralized case conversion (snake_case, camelCase, PascalCase, kebab-case)
  - Unified string escaping for different contexts (JSON, GraphQL SDL, docstrings)
  - Consistent identifier sanitization with language-specific rules
  - Improved code quality and consistency across all generators

### Fixed

- **OpenAPI generators**: Critical bug fixes affecting generated code quality
  - Ruby: Fixed multi-line comment handling causing syntax errors
  - PHP: Corrected parameter ordering violations
  - TypeScript: Resolved forward reference errors in type definitions

- **OpenRPC generators**: Fixed serialization issues causing double JSON encoding

- **AsyncAPI generators**: Fixed critical type mapping issues across all languages

## [0.6.2] - 2025-12-28

### Fixed

- Version bump and test app updates for consistency

## [0.6.1] - Previous Release

See git history for detailed changes.

---

## Project Structure

### Codegen Modules

```text
crates/spikard-cli/src/codegen/
├── common/              # Shared utilities (case conversion, escaping, sanitization)
├── quality/             # Quality validation framework
├── formatters/          # Language-specific formatters
├── graphql/             # GraphQL schema generators
├── openapi.rs           # OpenAPI generators
├── openrpc/             # OpenRPC generators
├── asyncapi/            # AsyncAPI generators
└── [language].rs        # Individual language generators
```

### Init Module

```text
crates/spikard-cli/src/init/
├── engine.rs            # Core initialization orchestration
├── scaffolder.rs        # ProjectScaffolder trait
└── [language].rs        # Language-specific scaffolders
```

## Contributing

When adding new features or generators:

1. Use shared utilities in `codegen/common/` for case conversion and escaping
2. Validate generated code using `codegen/quality/QualityValidator`
3. Add fixtures to `testing_data/` for new scenarios
4. Update this changelog with all changes
5. Run `task test` to ensure quality gates pass

For detailed guidelines, see:

- [Code Generation Architecture](docs/adr/0004-code-generation.md)
- [Project Initialization Guide](docs/init-command.md)
- [Codegen Modernization](docs/codegen-modernization.md)
