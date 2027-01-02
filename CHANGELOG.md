# Changelog

All notable changes to the Spikard project are documented in this file.

Releases from 0.18.0 on have the sections Breaking, Added, Changed, Fixed and Internal, in this order. Read Breaking
before you upgrade: each entry links its section of a
[migration guide](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/). Internal holds what changes nothing for
users, such as build, test and generator work. Older releases keep the form they were published in.

A release that changes the [MCP protocol revision](https://goldziher.github.io/spikard/concepts/versioning/#mcp-protocol-revision)
has a line for it, under Changed, or under Breaking if a client can break:
`MCP protocol revision: <old> to <new>. Tool schemas: unchanged, or what changed.`

Before 1.0.0 any 0.x release can break. From 1.0.0 the project follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking

- Rust: the stable API of `spikard` and `spikard-http` names no axum type. `App::into_router` returns an `AppService`. The router, the items that attach or take one, and the helpers that name axum or axum-test types need the new feature `unstable-axum`. `spikard::Body` is `bytes::Bytes`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#axum-types))
- Rust: `RouteBuilder::request_body`, `response_body` and `params` take a type that implements the new trait `spikard::Schema`, not `schemars::JsonSchema`. `spikard::impl_schema!` implements it. Generate the Rust code of `spikard generate openapi` again. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#typed-schemas))
- Rust: no public function of `spikard`, `spikard-core` or `spikard-http` returns a `String` as its error. `Method::from_str`, route building, schema compilation, the OpenAPI, AsyncAPI and testing helpers, `validate_jsonrpc_method_name` and the closure of `provide_factory` have typed errors. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-types))
- Rust: `AppError`, `DependencyError`, `ErrorCondition`, `ParameterSource` and `BackgroundSpawnError` are `#[non_exhaustive]`, so a `match` on them outside their crate needs a wildcard arm. `LiveSseEvent` and `BackgroundJobError` can no longer be built with a struct literal. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#non-exhaustive-types))
- MCP protocol revision: every revision that `rmcp` knows (`2024-11-05` to `2025-11-25`) to `2026-07-28` only. Tool schemas: unchanged. `spikard mcp` refuses an `initialize` handshake and every earlier revision with error `-32022`, over stdio and HTTP, and HTTP has no sessions. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#mcp-protocol-revision))
- `spikard mcp` over stdio without a project root starts for every client. It asks a client with MCP roots for them during a tool call, and a call from a client without them fails with `no_project_root`; before, such a server did not start. `McpServerError::Workspace` is gone. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#mcp-project-root))
- `spikard generate graphql` names its file after `--target`: `types`, `resolvers` or `schema`. Only `all` and `rbs` still write `graphql_schema`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-file-names))
- `spikard generate jsonrpc` writes an RFC 9457 problem document with a registered `code` as the `data` of every error that the dispatcher makes, and the `-32602` document lists what failed in `errors`. The generated Rust code needs `tracing` among the dependencies of your crate, and logs a result that cannot be serialized. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#json-rpc-error-data))
- The Rust code of `spikard generate asyncapi` creates one handler for each connection from its `WebSocketContext` or `SseContext`. `Handlers` has an associated type and a factory for each channel, and a trait for each channel replaces its method. A WebSocket handler gets the `WebSocketSender`, and every SSE client gets all events of its own handler. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#generated-rust-asyncapi-handlers))
- Every HTTP error that the server makes is an `application/problem+json` document with a registered `code`. This replaces empty and plain-text bodies, `{"error": ...}` and `{"detail": ...}`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- A 401 has one fixed detail and a `WWW-Authenticate` header; it no longer says which check failed. The server logs the reason, in the events `JWT authentication failed` and `API key authentication failed`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- The body of a 500 from a handler or a hook, and the error object of a failed JSON-RPC call, no longer contain the text of the failure. The server logs it. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- A dependency that cannot be resolved is a 500 `dependency_error` without the cause; a failed factory answered 503 before. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- A binding handler that returns an invalid HTTP status, header name or header value answers 500 instead of 200 or a response without the header. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- The server and a route take the same authentication settings, `JwtConfig` and `ApiKeyConfig`; `JwtAuthConfig` and `ApiKeyAuthConfig` are gone. A setting is on when it is present, `JwtConfig.key` replaces `secret` and `public_key`, and an unknown field is an error. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#authentication-settings))
- An authentication setting that cannot work stops the server at startup: a key source that cannot verify the configured algorithm, an HMAC secret shorter than 32 bytes, an empty audience or issuer, no API key, an empty API key, an invalid header name or an empty query parameter name. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#authentication-settings))
- A token must have an `aud` claim when `JwtConfig.audience` is set, and an `iss` claim when `issuer` is set. With an empty `audience` the claim is not checked, so a token that names an audience is accepted. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#authentication-settings))
- API keys are read from the header only. A key in the query string (`api_key`, `apiKey` or `key`) is no longer accepted. To accept one, set `ApiKeyConfig.query_parameter` to the name of the parameter; access logs, proxy logs and traces record the URL and the key in it. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#api-keys-in-the-query-string))
- API keys in `ApiKeyConfig` and the secret of `JwtKeySource::Secret` are `SecretString` values in Rust, which overwrites its memory on drop. Debug output of a configuration shows `[redacted]` in place of JWT secrets and API keys, and serializing a `JwtConfig` or `ApiKeyConfig` leaves them out. The language bindings still take plain strings. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#authentication-settings))
- Rust: `spikard_http::jwt_auth_middleware` is no longer public, and `api_key_auth_middleware` takes an `ApiKeyVerifier` as its state. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#authentication-settings))
- `RateLimitConfig` counts `requests` per `period_ms` (default 100 per 1000 ms). `per_second` and `ip_based` are gone: use `requests`, and `key` with `client_address` (the default) or `global`. `burst` is optional and defaults to `requests`. `max_keys` caps the tracked client addresses, 100,000 by default; new addresses beyond the cap share one bucket. Unknown fields and unusable values are rejected. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#rate-limit-settings))
- The settings of `ServerConfig` apply to every route: also to static files, the OpenAPI and AsyncAPI documents, `/docs`, `/redoc`, JSON-RPC, WebSocket and SSE routes, and routers added with `App::merge_axum_router`. This covers authentication, the rate limit, the timeout, compression and request IDs. To serve such a route without credentials, list it in `ServerConfig::public_routes`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#server-settings-on-every-route))
- A route with a static response applies its own authentication, authorization, rate limit, CORS, request ID, timeout, compression, schema and lifecycle hooks. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#server-settings-on-every-route))
- The fallback of a router passed to `App::merge_axum_router` or `App::attach_axum_router` is not used. Attach a wildcard route instead. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#router-fallback))
- `ServerConfig::max_body_size` and the body limit of a route apply to every route that reads a body, whatever its content type and schema. The limit of a route replaces the one of the server. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#request-size-limits))
- Multipart uploads are limited by `ServerConfig::multipart`, or by the `multipart` setting of a route: at most 100 parts, 10 MiB per file, 1 MiB per text field and a filename of 255 bytes by default. A filename over its limit answers 400, any other excess 413. The whole body must fit in the body limit. A body is parsed as multipart only when its `Content-Type` is `multipart/form-data`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#request-size-limits))
- A WebSocket route closes the connection with code 1009 for a frame over 64 KiB or a message over 1 MiB, and answers a handshake with 403 `origin_not_allowed` when the `Origin` header is not the origin of the server. A handshake without an `Origin` header is accepted. `ServerConfig::websocket` and `WebSocketRoute::config` change the limits and the allowed origins. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-limits-and-origins))
- Every JSON Schema, including those for WebSocket messages, SSE events and AsyncAPI payloads, is compiled by `SchemaValidator` with the same limits. Patterns run in linear time, so a `pattern` with lookaround or backreferences is refused when the schema is compiled. `$ref` resolves inside the document only, a schema is at most 1 MiB, and it is read as JSON Schema 2020-12 with `format` checked. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#json-schema-rules))
- `POST /asyncapi/parse` and `POST /asyncapi/validate` are served only when `AsyncApiConfig::enable_dev_endpoints` is set; `enabled` alone serves `GET /asyncapi.json`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#asyncapi-development-endpoints))
- Static file serving answers 404 for a path with a segment that starts with a dot, such as `.env` or `.git/config`, and for a symlink whose target is outside the configured directory. Set `allow_well_known` or `allow_external_symlinks` on `StaticFilesConfig` to opt out of a rule. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#static-files))
- The server does not start when a static files directory does not exist, or when its `route_prefix` is `/` or does not start with `/`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#static-files))
- Python, Ruby and Elixir: `App` applies its `ServerConfig` when it runs; it was ignored before, so check the options your application already sets. `host` must be an IP address: `localhost` now stops the server from starting. `workers` still has no effect. A configuration that does not parse raises an error that names the option: `ValueError` in Python, `ArgumentError` in Ruby and Elixir. In Elixir, a value that the server refuses, such as `localhost`, makes `run` return `{:error, reason}`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#server-configuration-in-bindings))
- `ServerConfig`, `CorsConfig` and every configuration type inside them reject an unknown field, as the authentication, rate limit and multipart settings already did; it was ignored before. In Node, `app.config` now throws a `TypeError` for an unknown key and for an invalid value. In Elixir, a server configuration that does not parse raises `ArgumentError` instead of `ErlangError`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#unknown-configuration-fields))
- Python, Ruby and Elixir: `App` applies its `ServerConfig` when it runs; it was ignored before, so check the options your application already sets. `host` must be an IP address: `localhost` now stops the server from starting. `workers` still has no effect. An invalid value raises an error that names the option: `ValueError` in Python, `ArgumentError` in Ruby, `ErlangError` in Elixir. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#server-configuration-in-bindings))
- Ruby: `Spikard::Body` is gone and `Spikard::ParamBase` is private. `Spikard::Header.new` no longer takes `convert_underscores:`, and `Spikard::Path.new` takes `schema:` only. Declare a body with `body:`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#ruby-parameter-descriptions))
- Removed the old `SseEvent` type from every binding, because no binding could register a Server-Sent Events route with it; `TestingSseEvent` stays. Python, TypeScript and Ruby export a new `SseEvent`, which their test clients return. Python and Ruby `sse` routes yield it; TypeScript routes yield `SseEventInput`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#sseevent-in-bindings))
- Python: `StaticFilesConfig` is a frozen dataclass instead of the native class, like the other configuration types. It has no `to_json` method. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#python-static-files-configuration))
- PHP: the application class is `Spikard\App`, which Composer loads from the library in `packages/php`. The global class `App`, the directory `packages/php/spikard` and the extension class `Spikard\Php\App` are gone. The methods `registerGraphqlRoute` and `registerGraphqlSdlRoute` of that class have no replacement; their routes were never served. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#php-application-class))
- Node: `App` throws a `TypeError` that names the option for an unknown route option or server setting, also in nested objects, and for a value of the wrong type. `config` took other names, such as `max_body_size`, and passed them on. Route options and settings that 0.17.2 and earlier ignored, `jwtAuth` among them, now apply, so check the ones your application sets. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#node-route-options-and-server-configuration))
- Node: the types of `@spikard/node` describe the `App` that runs, and `@spikard/node/service` has its own types. `RouteBuilder` is declared with its constructor, `new RouteBuilder(method, path)`. An unknown route option throws. The core now checks a body against the input side of its zod schema, so fields with a default are optional and unknown keys are dropped instead of rejected. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#node-application-types))
- Elixir: handlers receive a `Spikard.Request` instead of a `Spikard.Conn`. Its `raw_body` is a binary; it was a list of integers. `Spikard.App.new/1` ignored its options; it now takes only `config`. Every public function of `Spikard.App` and `Spikard.Request` has a typespec. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#elixir-handlers))
- Elixir: removed `Spikard.App.get_decorator/2` and the other `*_decorator` functions. Use `Spikard.App.get/3` and the other verb functions. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#elixir-handlers))
- Ruby: `Spikard::App#add_route` and the verb methods raise the original exception class. An unknown middleware key or an unsupported HTTP method is an `ArgumentError`; it was a `RuntimeError`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#ruby-registration-errors))
- Java: the jar needs JDK 25 and no longer needs `--enable-preview`. Its class files were marked as preview classes before, so one JDK release could load them, and only with the flag. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#java-25))
- Java: `App.get`, the other verb methods and `App.registerAppRoute` return the app instead of an `int`, and throw an `IllegalStateException` with the reason when the server rejects the route. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#java-route-registration))
- Java: `App` serves once, and `close()` throws while `run()` serves. `App.config` takes a `ServerConfig`, `App.start()` returns a `Server` with `address()` and `stop(Duration)`, and `ServerConfig.Builder.withPort` accepts an `int`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#java-server-lifecycle))
- Kotlin: `dev.spikard:spikard-kotlin` is an extension of `dev.spikard:spikard`, which it now depends on, and needs JDK 25. It adds a route DSL (`App.routes`), `suspend` handlers and request helpers in the package `dev.spikard`. The wrapper classes of `dev.spikard.kt`, the repeated Java classes and the JNA dependency are gone. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#kotlin-package))
- Kotlin-Android: `dev.spikard:spikard-android` no longer has `App`, `RouteBuilder` and `GraphQLRouteConfig`, which had no public constructor. It provides codecs, validation and configuration, not a server. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#kotlin-android-package))
- Go: `cmd/setup` no longer has `-link`. It links the shared library only; `-link static` could not link on every platform. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#go-native-library-setup))
- Go: a handler is `func(ctx context.Context, req *Request) (*Response, error)`, and registration takes the path first. `ctx` ends when the client disconnects. A typed handler is `func(ctx context.Context, req *Request, dto any) (any, error)`. `HTTPError` answers with its problem; any other error and a panic answer 500. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#go-handlers-and-server))
- Go: `App.Start(ctx)` returns a `*Server` with `Addr` and `Shutdown(ctx)`, and `App.Run(ctx)` serves until the context is cancelled. They replace the old `Run`, `StartBackground` and `ServerHandle.Stop`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#go-handlers-and-server))
- C#: `App` has PascalCase methods that throw `SpikardException`, handlers of type `Func<Request, CancellationToken, Task<Response>>` or `Func<Request, Response>`, and `StartAsync`, `RunAsync`, `StopAsync` and `DisposeAsync`. `StopAsync` and `RunAsync` throw if requests are still in flight at `ShutdownTimeout`. A `SpikardHttpException` answers with its problem. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#c-application-class))
- Dart: the package exports a typed `App`. Create it with `await App.create(port: 8000)`, register handlers with `app.get(path, (request) => Response.json(...))`, and catch `SpikardException`. `Response` is the new handler response. The generated DTO of that name, `createResponseFromJson`, `RouteBuilder.sync_()` and `GraphQlRouteConfig.default_()` are gone; use `GraphQlRouteConfig.newInstance()` for the last one. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#dart-application-class))
- The Dart package needs `json_annotation` 4.12 or later. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#dart-json-annotation))
- Swift: a route that the app rejects throws `ServiceError.registrationFailed`, and a handler reply that is not valid answers 500. Before, the route was dropped silently and the reply became an empty 200. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#swift-registration-errors))
- WebAssembly: removed `handle_request`. JavaScript code could not install a router, so every call returned an empty 200. The package provides types, validation and configuration, not a server. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#webassembly-request-handler))
- `HandlerResult` fails with `spikard::HandlerError` instead of `(StatusCode, String)`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-errors))
- Validation failures are in `ProblemDetails::errors`, not in `extensions["errors"]`; the JSON keeps the key `errors`. `ProblemDetails::with_extension("code", ..)` sets the `code` field. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-errors))
- Removed the `ProblemDetails::TYPE_*` constants (use `ProblemCode::type_uri`) and `ProblemDetails::internal_server_error_debug`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-errors))
- Rust: `Handler::call` takes one argument, the `RequestData`, and `HandlerResult` holds a `spikard::HttpResponse` instead of an axum response. The fields of `RequestData` and `SseEvent` are read through accessors. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-and-request-types))
- Rust: removed `HandlerResponse` and `RequestContext::request()`. Use `HttpResponse` and `RequestContext::data()`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-and-request-types))
- Rust: `Handler::capabilities()` replaces `prefers_raw_json_body`, `prefers_parameter_extraction`, `wants_headers`, `wants_cookies`, `wants_request_extensions` and `static_response`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-capabilities))
- Rust: `Dependency::resolve` and factory closures receive the request once, as `&RequestData`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#dependency-resolution))
- Rust: `RequestContext::json` follows the declared content type: JSON sent as `text/plain` to a route without a request schema answers 415. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#content-type-of-json-bodies))
- `App::register_graphql_route` and `App::register_graphql_sdl_route` are removed from `spikard` and from every binding, together with `AppError::GraphQL` and the `DynamicSchemaConfig` and `FieldErrorSpec` re-exports. They served fixture schemas. In Rust, mount your own `GraphQLHandler` with `App::route`; the SDL types remain in `spikard_graphql`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-in-rust))
- `GraphQLExecutor::new` takes an `async_graphql::Schema::build(...)` builder instead of a finished schema, and applies the default limits. Use `GraphQLExecutor::with_config` to change them, or `GraphQLExecutor::with_introspection` to pass a finished schema. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-in-rust))
- `GraphQLExecutor::execute` takes a `GraphQLRequestPayload` and a `GraphQLRequestContext`. `DynamicGraphQLHandler::handle` is removed; use `execute_dynamic`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-in-rust))
- A GraphQL POST request must have a JSON content type, and `variables` must be an object or `null`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-in-rust))
- GraphQL requests that fail before execution answer with an RFC 9457 problem document instead of a GraphQL `errors` array: 400 for malformed JSON or a malformed URL, 422 for a request of the wrong shape, 405, 413, 415 and 500, without the internal cause. There is no switch for the old format. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- Rust: a typed body, query or path that does not match the type of `RequestContext::json`, `query` or `path` answers 422 `validation_error`, a body of another content type 415 and a body that was not read 500. All answered 400. `From<BodyError>` for `HandlerError` maps a body of the wrong shape to 422 too. `AppError::Decode` holds a `DecodeError` instead of a `String`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#typed-extraction-errors))
- `GraphQLError::to_http_response` is removed; `GraphQLError::into_handler_result` gives the answer of the GraphQL handler. `GraphQLError::RateLimitExceeded` has the fields `message` and `retry_after`, and the wait time reaches the `Retry-After` header. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-in-rust))
- `GraphQLError::to_graphql_response` writes the `type` of the matching problem code for a failure outside the GraphQL document: `bad-request`, `unauthorized`, `forbidden`, `rate-limited` or `internal-server-error`. The `code` is unchanged. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-in-rust))
- GraphQL schemas are limited by default: introspection is off, query depth is limited to 15 and query complexity to 1000. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#graphql-limits))
- Dependency injection is always compiled in the Rust crates, and the Cargo feature `di` of `spikard`, `spikard-core` and `spikard-http` is gone. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#dependency-injection-feature))
- Removed the Cargo features `wasm` (`spikard-http`) and `subscription` (`spikard-graphql`), which gated no code. GraphQL subscriptions are not supported. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#empty-features))
- `ServerConfigBuilder::build` returns `Result<ServerConfig, ConfigError>`. `provide_value`, `provide_factory` and `provide` no longer panic on a duplicate key; `build` returns the first registration error. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#fallible-configuration-builder))
- Removed `spikard_http::Server::init_logging` and the `SPIKARD_WS_TRACE` environment variable. The library no longer installs a `tracing` subscriber; the application does. WebSocket frames are `trace` events with a kind and a size. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#logging-setup))
- Removed `RawResponse`, `StaticAsset` and the `bindings` modules of `spikard-core` and `spikard-http`. Nothing in Spikard used them. `spikard-core` no longer depends on `brotli` or `flate2`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#unused-types))
- Removed the modules `app` and `codegen::quality`, `CodegenEngine::execute_validated` and `cli::run_from_env` of `spikard-cli`, and the module `openapi` of `spikard-codegen` with its document types. `cli::run_from` returns a `CliError`, and the MCP server functions take a `Workspace`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#command-library))
- Every `spikard generate` command takes the same flags. ([migration](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/#flags-of-spikard-generate))
  - `--out` names a directory, created if missing; the default is `generated` for every command. The CLI chooses the file names, for example `graphql_schema.py`.
  - `--output` and `-o` work for one minor release, with their old meaning except for `generate openapi`, `generate asyncapi` and `generate jsonrpc`, where they name a directory. They are hidden and print a deprecation warning to stderr.
  - `--stdout` of `generate openapi`, `generate graphql` and `generate protobuf` prints the code instead of writing it. `generate openapi` no longer prints without it.
  - `--lang` no longer defaults to `python`: pass it or set `generate.lang` in `spikard.toml`. `generate sql` takes one language per run.
  - The MCP tools take `out` instead of `output`, need a `language` unless `spikard.toml` names one, and have `stdout` where the command has it. `generate_sql` takes `language` instead of the list `lang`.
- Removed `spikard testing asyncapi`, `spikard generate php-dto` and the MCP tools `generate_asyncapi_fixtures`, `generate_asyncapi_test_app`, `generate_asyncapi_bundle` and `generate_php_dto`. They served this repository only, which runs them as the example `repository-tools` of `spikard-cli`. ([migration](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/#commands-that-are-gone))
- The CLI runs in one project root and refuses paths outside it. `init` and `generate` stop instead of replacing a file without the header of Spikard, unless `--force` is given. Several v0.18 generators wrote no such header, among them the JSON-RPC and SQL generators: run them once with `--force`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#project-root-and-existing-files))
- `generate asyncapi` and `generate jsonrpc` create their handlers once. A later run keeps the file and reports a warning; `--force` replaces it. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#project-root-and-existing-files))
- `spikard generate` no longer runs language toolchains on its output; `spikard doctor` does. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#checks-after-generation))
- The CLI exits with a different code for each kind of failure, and writes diagnostics to stderr. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#exit-codes))
- `spikard generate openapi` renders Rust, Python, TypeScript and Ruby from templates over one representation, which reads OpenAPI 3.0 and 3.1. The output uses the API of the published packages, for example `App` in Python and `RouteBuilder` in Rust. Names of models and handlers can differ from earlier output. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#generated-names-and-text))
- Every generator escapes names and text the same way. A reserved word gets a trailing underscore, or a raw identifier in Rust. PHP and Ruby literals use double quotes, PHP GraphQL resolver methods are camelCase, PHP Protobuf namespace segments are PascalCase, and a PHP enum case that starts with a digit is `N123` instead of `Value123`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#generated-names-and-text))
- `spikard generate openapi` writes a directory instead of one file. Spikard replaces the models, the routes, the client and the tests in it on every run, and creates the handler file once and then leaves it to you. The routes declare what the handlers have to provide, so a new operation without a handler fails the type check (Ruby: when the application starts; Elixir: a compiler warning). ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#output-directories))
- `spikard generate asyncapi` writes a directory with models, routes, handlers and a test for every channel, for Rust, Python, TypeScript and Ruby. Later runs replace everything except the handlers. In Rust, a channel with security requirements gets no code, and neither does an open channel whose address overlaps it; a warning names the reason. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#output-directories))
- `spikard generate jsonrpc` writes a directory with models, a dispatcher and a handler file that later runs leave alone. A method without an implementation answers with the JSON-RPC error `-32601`, and params that do not fit answer with `-32602` and an RFC 9457 problem document with the `code` `validation_error` as data. PHP and Elixir are previews without typed params (#335). ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#output-directories))
- `spikard generate protobuf` compiles schemas with `protox`. An import or type name that does not resolve is an error with its position; before, a missing import was skipped. A file without a `syntax` line is proto2 and is rejected. Imports are searched next to the schema and in the `--include` directories, no longer next to each imported file, and cannot contain `..`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#protobuf-schemas))
- Removed the PHP and Elixir output of `spikard generate asyncapi`, and the AsyncAPI test applications. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#asyncapi-commands))
- Removed the OpenAPI generators `PythonGenerator`, `TypeScriptGenerator`, `RustGenerator` and `RubyGenerator`, the `asyncapi::generators` module and `codegen::common::{case_conversion, escaping, identifier_sanitization}` of `spikard-cli`, and the escaping and case helpers of its GraphQL and Protobuf generators. Use `spikard_codegen::backend` and `spikard_codegen::escape`. In `spikard_cli::codegen`, `MessageDef` has no `nested_messages` and `nested_enums`, and `FieldDef` has `oneof` instead of `default_value`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#command-library))
- Each option value has one spelling: the SQL dialect aliases and the DTO and decimal mode names with an underscore are gone. The MCP tools compare values case-sensitively. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#option-spellings))
- The MCP server needs a project root, from `--root`, a `spikard.toml` or the roots of the client. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#mcp-project-root))
- The HTTP transport of the MCP server requires a bearer token, refuses requests of foreign websites, and listens on loopback addresses unless `--allow-non-loopback` is given. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#mcp-over-http))
- The MCP tools reject unknown arguments, return errors as structured results, and have new result shapes. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#mcp-tool-schemas))
- The MCP tool `validate_asyncapi` is now `validate`, with `kind` and `spec`. `init_project` takes `from` instead of `schema_path`, which was never used. ([migration](https://goldziher.github.io/spikard/migration/v0.18-to-v0.19/#mcp-tools))
- C ABI: the functions that register a handler take a sixth argument, `context_free`. The library calls it once for each registration, after the last call of the handler or when the registration fails. Pass null if the context needs no cleanup. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-cleanup))
- C ABI: `spikard_last_error_code` answers a separate code for each variant of the core errors, from 100. Before, it answered one code for all of them. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#codes-of-application-errors))
- `spikard.h` names its generated types `SpikardHandle` and `SpikardErrorCode` instead of `SPIKARDAlefHandle` and `SPIKARDAlefFfiErrorCode`. An invalid argument sets the last-error code 6 instead of 1, and invalid JSON sets 7 instead of 2. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#c-type-names-and-error-codes))
- `spikard.h` no longer defines `SPIKARD_FEATURE_DEFAULT` and `SPIKARD_FEATURE_DI`. Remove guards on them. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#feature-macros))
- C ABI: removed `spikard_app_ep_into_router`, which dropped the router it built, and the `_free` functions of types that no function creates. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#removed-functions))
- Python, Ruby, PHP and Elixir: every route is registered with the method, the path, the handler and then the options, in the form of each language. The low-level ways to register a `RouteBuilder` are gone in Python, Ruby and Elixir. In PHP, `route` takes a method and a path, the handler comes second, and the body class is the named argument `body`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#route-registration-in-bindings))
- Node: `App.registerRoute` is now `App.route`. `@spikard/node` exports one `App` and no low-level name: `Method` and `RouteBuilder` are exports of `@spikard/node/service` only. `appRun`, `appIntoRouter`, `HandlerResult`, `HookRegistry`, `IntoHandler`, `RequestData`, `GraphQLErrorInfo` and the runtime value `Request` are not exported. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#route-registration-in-bindings))
- Node: the middleware settings of a route move into its `middleware` option. Before: `app.get(path, { jwtAuth, bodyLimit: 1024 }, handler)`. After: `app.get(path, { middleware: { jwtAuth, bodyLimit: 1024 } }, handler)`. A flat setting is a `TypeError` at registration. `new App({ config })` takes the server configuration, and any other constructor argument is now a `TypeError`; `app.config()` stays. Regenerate TypeScript that `spikard generate openapi` wrote for protected routes. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#node-route-options-and-server-configuration))
- Python, Node, Ruby, PHP and Elixir: a body declared on a GET, HEAD, OPTIONS, TRACE or CONNECT route is an error at registration. In Python, a structured parameter of a DELETE route is now the request body; it was read from the query. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#route-registration-in-bindings))
- Ruby: handlers run at the same time on several threads, so state that they share must be thread-safe. `workers: 1` keeps one handler at a time. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-threads))
- Python: at most as many `def` handlers as CPUs plus 4, and never more than 32, run at the same time; more requests wait. Raise the limit with `App(sync_workers=...)`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#handler-threads))
- Java: `dev.spikard.SpikardRs` is package-private. Call the same functions on `dev.spikard.Spikard`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#java-native-class))
- The root keywords of a parameter schema apply to every route, also to one whose path has a typed placeholder, such as `{id:int}`. `$defs`, `allOf` and every other keyword beside `type`, `properties` and `required` were dropped, so their rules were not enforced. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#path-parameters))
- A path placeholder without a type, such as `{id}` or `{*rest}`, is a required string parameter of its route. `validated_params` contains it. A placeholder is required even if the parameter schema marks it `optional`. `/openapi.json` lists every placeholder as a path parameter, typed ones included. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#path-parameters))
- The server is not built with a route whose CORS policy allows the origin `*` together with credentials, nor with a route that has `authorization` when no `jwt_auth` applies to it. The first rule includes the policy of `WebSocketRoute::cors`, unless `WebSocketConfig::allowed_origins` is set. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#routes-that-cannot-be-served))
- Every request passes through the same steps in one order, whatever the source of its route is; [Middleware](https://goldziher.github.io/spikard/concepts/middleware/#request-pipeline) lists them. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#server-settings-on-every-route)) The effects:
  - A setting on a route replaces the one of the server: timeout, body limit, rate limit, compression, request ID and credentials. `request_id` with `enabled: false`, and `compression` with both encodings off, turn off the setting of the server for the route.
  - The rate limit counts a request before its credentials are checked, and every rejection by a later step has the CORS headers of its route.
  - An unknown path, and a method that a path does not accept, get the settings of the server. With `jwt_auth` or `api_key_auth` there, a request without credentials gets 401 instead of 404 or 405.
  - A JSON-RPC call runs the rate limit, credentials, hooks and schemas of the route that its method belongs to, also for each item of a batch. A call to an unknown method needs the credentials of the server. A single call takes one token of the rate limit of the server.
- A JSON-RPC call whose handler or hook answers with a 4xx or 5xx status gets an error object instead of a `result`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- The `data` of a JSON-RPC error object is the problem document of the failure, with its registered `code`. It replaces `data.details`. A 429 has the seconds to wait in the member `retry_after`, and the body of a 4xx that the handler answered is in the member `body`, or takes the place of the document if it is one. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
  - The error code follows from the status: `-32602` for 400 and 422, `-32001` for 401, `-32003` for 403, `-32004` for 404, `-32029` for 429, `-32603` for 500 and `-32000` for any other.
- A JSON-RPC request with notifications only answers 204 without a body. An `id` of `null` is an identifier, so that call gets an answer. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- A JSON-RPC call whose `params` are a number, a string or a boolean gets `-32600`. `params` of `null` count as absent. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- An invalid item of a JSON-RPC batch gets its own `-32600` error and no longer fails the batch. A call needs `"jsonrpc": "2.0"`. The calls of a batch run at the same time, at most eight, and the answers keep the order of the calls. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- A JSON-RPC method name that two routes have, that is not valid or starts with `rpc.`, and a method on a route with path parameters are errors when the router is built. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- `JsonRpcMethodInfo::params_schema` validates the `params`. Without it the request schema of the route does. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- The handler of a JSON-RPC method sees the HTTP method and the path of its route instead of those of the JSON-RPC endpoint. A panic in it ends that call with `-32603`; before, the whole request answered 500. An answer that is a stream is an error. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- The hooks of `ServerConfig` and `App` run on every route, in the order of registration. `lifecycle_hooks` on a route only names hooks that the route relies on, and a name that is not registered for its phase stops the build. The `on_response` hooks also run for static files, documents, SSE and WebSocket routes, attached routers, gRPC calls and unknown paths. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#lifecycle-hooks))
- Validation runs between the `pre_validation` and the `pre_handler` hooks. Both receive the body, and what they change reaches the handler. `pre_handler` no longer runs for an invalid request. An `on_request` hook runs before the body is read; a body that it sets replaces the one of the client on every route. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#lifecycle-hooks))
- `on_error` hooks run for every failure from the `on_request` hooks on: a failed hook, 401, 403, a rejected body, a missing dependency, an error of the handler, a panic, and any 5xx response. They do not run for an unknown route or method, the rate limit, a declared `Content-Length` over the limit, or a 4xx response that the handler returns. They run for each JSON-RPC call that fails. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#lifecycle-hooks))
- The declared `Content-Type` alone decides how a body is parsed. A form field that occurs more than once is an array, and without a request schema every form value stays text. The body and the content type of a form reach the handler unchanged; its fields are in `RequestData::json`. A multipart body without a boundary answers 400. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#request-body-and-headers))
- Two routes with the same method and path, and paths that conflict, are an error when the router is built, also with the routes of an attached router. An attached route at the path of a handler route with a trailing slash answers there. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#routes-that-cannot-be-served))
- Rust: `spikard::App` is the one way to build a server. `server::build_router_with_handlers`, `server::build_router_with_attached_routers`, `Server::with_handlers`, `Server::with_handlers_and_metadata` and the export of `RouterBuilder` are removed from `spikard-http`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#building-a-router))
- `ServerConfig` has new limits. `None` is the default of a limit, and 0 turns it off. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#limits-and-timeouts))
  - `header_read_timeout_ms` (10 seconds) closes a connection without a complete request head.
  - `response_headers_timeout_ms` (30 seconds) replaces `request_timeout`, which had no default.
  - `stream_idle_timeout_ms` (60 seconds) closes a response stream, an SSE stream or a WebSocket connection that stays silent. Only events, body chunks and text or binary messages count; keep-alive comments, pings and pongs do not. It also closes a connection whose client takes no data of a response for that long.
  - `shutdown_timeout_ms` (30 seconds) replaces `shutdown_timeout`, and `handle_signals` replaces `graceful_shutdown`.
  - `max_body_size` defaults to 1 MiB instead of 10 MiB, and `None` is that default instead of no limit.
- A `request_timeout` of 0 on a route turns the limit off. Before, every request to the route got 408. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#limits-and-timeouts))
- A `body_limit` of 0 on a route turns the limit off. Before, every request with a body got 413. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#limits-and-timeouts))
- `BackgroundTaskConfig.max_queue_size` limits the tasks that wait for a running one. Before, waiting tasks left the queue, so their number had no limit. With background tasks enabled, a `max_queue_size` or `max_concurrent_tasks` of 0 is an error when the server is built. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#settings-that-had-no-effect))
- The server binds `ServerConfig::port` and no longer reads the port from the environment variable `SPIKARD_SERVER_PORT`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#limits-and-timeouts))
- Rust: a WebSocket or SSE route takes a factory that creates one handler or producer for each connection, so two connections never share state. `App::websocket` and `App::sse` take the factory and return a `Result`; `App::websocket_route` and `App::sse_route` take a route with its own settings. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-and-sse-routes-in-rust))
- Rust: `WebSocketHandler` has `on_open`, `on_message` and `on_close`, and sends through a `WebSocketSender`. `SseEventProducer::next_event` and `on_disconnect` take `&mut self`; `on_connect` is gone, use the factory. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-and-sse-routes-in-rust))
- Rust: a WebSocket handler gets every message as it arrived, binary messages and text that is not JSON included. `WebSocketRoute::format(MessageFormat::Json)` or a schema makes a route accept JSON text only; the client then gets a problem document for any other message. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-and-sse-routes-in-rust))
- A WebSocket connection that ends because its handler failed has close code 1011 with an empty reason. The reason was `internal error`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- An SSE event that does not match the schema of its route is not sent. The client got `data: validation_error` in its place. The server logs the location and the kind of each failure, without the data, and the stream goes on. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-and-sse-routes-in-rust))
- Rust: Removed `StructuredError` and `shield_panic`. Use `ProblemDetails`, and `catch_unwind` in your own code. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#building-a-router))
- Removed `GraphQLRouteConfig::enable_playground` and `is_playground_enabled`. The setting had no effect. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#settings-that-had-no-effect))
- Rust: Removed `WebSocketState`, `SseState`, `websocket_handler`, `sse_handler`, `App::websocket_with_schemas` and `App::sse_with_schema`. Use `WebSocketRoute` and `SseRoute`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-and-sse-routes-in-rust))
- A `validation_error` describes at most 100 failures, and the JSON of its `errors` is at most 64 KiB; only a text from your schema can make the first entry longer. An `input` that does not fit is `null`, a long property name in `loc` and `ctx` is cut and ends with `...`, and a `msg` does not quote a long value. A very large body gets one entry for the whole body. This applies to bodies, parameters, WebSocket messages and `POST /asyncapi/validate`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#error-responses))
- Rust: gRPC is a preview behind the Cargo feature `unstable-grpc`, which is off by default. `App::grpc_service` registers a `GrpcService` with its own `GrpcConfig`. No language binding has gRPC handlers. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#grpc-in-rust))
- Rust (`unstable-grpc`): a gRPC client gets the outcome of a call as a gRPC status. The status of a successful call is in the trailers. A call that fails before its response starts answers HTTP 200 without a body, with `grpc-status` and `grpc-message` in the headers. This includes a refusal by the server: 401 is `UNAUTHENTICATED`, 403 `PERMISSION_DENIED`, 408 `DEADLINE_EXCEEDED`, 413 and 429 `RESOURCE_EXHAUSTED`. A response that is silent for longer than `ServerConfig::stream_idle_timeout_ms` ends with `DEADLINE_EXCEEDED`, and one whose stream panics with `INTERNAL`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#grpc-in-rust))
- Rust (`unstable-grpc`): a client-streaming or bidirectional gRPC handler runs before the whole request is there, and reads each message when it arrives. An invalid message is an error of the stream, after the messages before it; before, the handler did not run. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#grpc-in-rust))
- Rust (`unstable-grpc`): `GrpcConfig::max_concurrent_streams`, the keep-alive settings and `request_timeout` take effect. A value of 0 is an error when the router is built. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#grpc-in-rust))
- Removed `ServerConfig::grpc`, in Rust and in every binding, and `GrpcConfig::enabled`. They had no effect. Python and Ruby no longer export `GrpcConfig` and `HookRegistry`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#the-grpc-option-in-bindings))
- Rust (`unstable-grpc`): removed `GrpcHandler::rpc_mode`. `GrpcService::method` sets the mode. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#grpc-in-rust))
- `ServerConfig::enable_http_trace` and the trace layer of tower-http are gone. The server opens one `tracing` span, `http.server.request`, for every request, also for one that a limit or a timeout refuses. It has the method, the route template, the status, the duration, the request ID and the trace ID. It replaces the span `http.request`, whose field `request_id` is now `http.request.id`. `spikard_http::telemetry::names` has the names. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#spans-of-requests))
- The spans `resolve_dependencies`, `cleanup_dependencies` and `call` are gone. `spikard.dependencies` and `spikard.handler` take their place; the cleanup has no span. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#spans-of-requests))
- `ServerConfig::max_connections` is 20,000 by default; it had no limit. At the limit a new client waits until another connection closes. Set it to 0 for no limit. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#limits-and-timeouts))
- A CORS policy of `*` no longer opens a WebSocket route to every origin. Without `allowed_origins` such a route accepts its own origin only; a policy that lists origins without `*` works as before. Set `allowed_origins` to `["*"]` to accept every page. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-limits-and-origins))
- The JSON-RPC endpoint answers 415 `unsupported_media_type` to a request without a `Content-Type` header, which it read as JSON before. Send `Content-Type: application/json`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#websocket-graphql-json-rpc-and-grpc))
- Python: a path, query, header or cookie parameter now enforces the `schema` of its `Path`, `Query`, `Header` or `Cookie` default and every constraint in `Annotated`, also `msgspec.Meta`. Both were ignored in some or all installs, so a request that was accepted can now answer 422. Registering a route with a constraint that its schema cannot express raises `ValueError`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#python-parameter-constraints))
- Swift: `Response.setHeader` and `setCookie` return the changed `Response`. They returned nothing and changed nothing. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#response-headers-and-cookies-in-bindings))

### Added

- Kotlin: `HttpRequest.validatedParams` holds the parameters that the parameter schema of a route declares, converted to their declared types.
- MCP protocol revision 2026-07-28 is pinned: `spikard_http::mcp::PROTOCOL_REVISION` names it. The [stability policy](https://goldziher.github.io/spikard/concepts/versioning/#mcp-protocol-revision) states how it changes ([#371](https://github.com/Goldziher/spikard/issues/371)).
- `spikard init --lang ruby` now writes a `Steepfile` that loads the gem's RBS signatures.
- Rust: `spikard::head` and `spikard::options` build HEAD and OPTIONS routes, like `spikard::get`.
- C#: `Request` has a public constructor that takes a method, a path and optionally a route, a query, headers, path parameters and a body, so a unit test can call a handler without a server. A constructed request does not parse a form or multipart body ([#462](https://github.com/Goldziher/spikard/issues/462)).
- A handler over the C ABI gets the claims of the verified JSON Web Token. The request JSON that `callback` receives holds them in `claims`, which is null for a route without JWT authentication; the C header says so. A Zig handler reads them with `Request.claims` and `Request.claimsAs`. The Go and C# requests have `Claims`, which needs the request view of [#253](https://github.com/Goldziher/spikard/issues/253) like the rest of their server APIs. ([#463](https://github.com/Goldziher/spikard/issues/463))
- The Python, TypeScript and Ruby packages export the problem codes with their status and type URI: the string enum `ProblemCode` in Python, the constant object and string union `ProblemCode` with `problemCodeDetails` in TypeScript, and the module `Spikard::ProblemCode` in Ruby. See [HTTP errors](https://goldziher.github.io/spikard/errors/#use-the-codes-in-your-language) (#460).
- Ruby: the verb methods, `route` and `add_route` take `params:`, a Hash of keyword name to `Spikard::Query`, `Path`, `Header` or `Cookie`. A keyword then gets its value from that source, with a default, a default factory, a header alias or a JSON Schema that the core validates; a value that fails the schema answers 422. These classes had no effect before (#459).
- Python, TypeScript and Ruby: `App.websocket` and `App.sse` register WebSocket and server-sent event routes, with a handler in the host language for each connection. A client that disconnects stops the producer of its events; in TypeScript, pending work has to observe `stream.signal`. ([#237](https://github.com/Goldziher/spikard/issues/237), [#238](https://github.com/Goldziher/spikard/issues/238))
- Python, TypeScript and Ruby: a test client, `TestClient.from_app` (`TestClient.fromApp`), serves an application on a free local port and opens WebSocket connections and event streams to it.

- `spikard generate openapi` writes a typed client and a test for every operation, for Rust, Python, TypeScript and Ruby. The tests call the application through the client and fail until you write the handlers (#333).
- `spikard generate openapi` writes typed unions for `oneOf` and `anyOf` in Rust, Python, TypeScript and Ruby. A discriminator selects the variant. PHP and Elixir report each union they widen (#332).
- `spikard generate openapi` wires `security` into the generated routes for Rust, Python, TypeScript and Ruby: JWT bearer tokens, API keys in a header, and roles. Secrets come from environment variables. Any other scheme gets an `authorize_<scheme>` function in the handlers file, which refuses requests until you write it, and a warning. `create_app`, `createApp` and `build_app` take a second argument, `security`, when the document has a scheme that the runtime checks. PHP and Elixir report each secured operation (#331).
- `spikard doctor` finds the language tools of a project and runs its type checks, linters and builds. It is an MCP tool too.
- `--format json` prints the document that the matching MCP tool returns, and `--dry-run` prints the planned writes.
- The default features of `spikard-cli` include the HTTP transport of the MCP server.
- PHP: `App::config(ServerConfig $config)` sets the server configuration. PHP serves one request at a time, so `workers` must be 1.
- PHP: `Spikard\App` has the methods `connect`, `trace` and `registerRoute`. A handler of `registerRoute` gets the whole request.
- Node: the typed `App` takes `query` and `params` schemas and has `connect` and `trace`. `@spikard/node/service` can be imported from an ES module.
- `spikard.toml`: `spikard generate` without a subcommand, and the MCP tool `generate_project`, generate everything that the file lists. `generate.lang` and `generate.out` are the defaults of the subcommands. An unknown key or invalid value is reported with its name and line, with exit code 3. The schema of the file is `docs/cli/schemas/spikard-toml.schema.json`.
- `spikard init` writes a `spikard.toml`, the example schema `api/openapi.yaml`, an `AGENTS.md` and an `.mcp.json` for coding agents.
- `spikard init --here` creates the project in an existing directory, such as a cloned repository. `--from <spec>` creates it from your own schema and generates its code in the same run.
- `spikard validate <kind> <spec>` and the MCP tool `validate` check OpenAPI, AsyncAPI, OpenRPC, GraphQL, Protobuf and SQL schemas and write nothing. A schema is valid if and only if code can be generated from it. Every diagnostic has a severity and a line with a column, or a JSON Pointer. An invalid schema exits with code 3.
- `spikard explain <code>` and the read-only MCP tool `explain_error` return what an error code means, when it occurs and how to fix it.
- The npm package `@spikard/cli` installs a prebuilt CLI for Linux (glibc 2.28 and newer), macOS on Apple silicon and Windows on x86-64, without a Rust toolchain.
- The agent plugin runs `@spikard/cli` through `npx` when `spikard` is not on `PATH`. Its error names install commands that need no cargo.
- `--check` and `--diff` on every `generate` command and its MCP tool. `--check` exits with 4 and lists the stale files if a run would change a file. `--diff` prints the changes as a patch for `patch -p1`. Neither writes a file.
- The C ABI has a version: `spikard_abi_version()` and `SPIKARD_ABI_VERSION`. The Go, Java and C# bindings check it when they load the library. In Zig, `App.init` checks it; call `checkAbiVersion()` first if you use other functions without an `App`.
- Ruby: the gem ships RBS signatures for `Spikard::App`, its parameter types and its errors.
- `spikard generate openapi` prints a warning for each construct that the generated code does not carry. The new `--strict` option, `strict` in `spikard.toml` and MCP, makes it fail instead.
- `create_app`, `createApp` and `build_app` of a generated project take a second argument, `security`, when the document has a scheme that the runtime checks (#331).
- `ProblemCode`: the registry of problem codes with status, title and type URI. `ProblemDetails` carries `code` and `errors`.
- `spikard_http::Error` (`spikard::HandlerError`), `BuildError` and `ServerError`.
- `GraphQLHandler` and `DynamicGraphQLHandler` accept GET: `query`, `variables` and `operationName` come from the URL. Only a query runs over GET; any other operation answers 405 with `Allow: POST` and is not executed. Register the handler on a GET route to use it.
- GraphQL resolvers can read the HTTP request (headers, cookies, dependencies and JWT claims) with `ctx.data::<GraphQLRequestContext>()`.
- `HttpResponse`, with JSON, text, bytes, byte streams and Server-Sent Events as bodies.
- `RequestContext::claims` returns the claims of a verified token.
- JWT verification with the RS, PS and ES algorithms and EdDSA, from a PEM public key or a JWKS URL. Keys from a JWKS are cached, and are fetched again for an unknown `kid` with a lower bound on the time between fetches. The JWKS source needs the Cargo feature `jwks`: on by default in `spikard`, off by default in `spikard-http`.
- `ServerConfig::security_headers` sets `Strict-Transport-Security`, `X-Frame-Options`, `Referrer-Policy` and the `frame-ancestors` directive of `Content-Security-Policy`. All are off by default, and an invalid value stops the server from being built.
- `ServerConfig.trusted_proxies` lists the reverse proxies whose `X-Forwarded-For` header names the client for rate limiting. It is empty by default, and then the header is ignored.
- Benchmark apps for Rust, Python, TypeScript and Ruby are generated from `testing_data/bench/workloads.json` with the e2e suites. `mise run bench:smoke` checks their responses, also under load.
- The docs site has a benchmarks page and its methodology. The tables are rendered from checked result files; no results are published yet.
- Python: a handler parameter declared `body: bytes = Body()` receives the request body as it was sent.
- Python: `App.on_startup` registers callbacks that run on the event loop of the application before the server listens, `App.loop` is that loop, and `App(sync_workers=...)` sets how many `def` handlers run at the same time.
- Ruby: handlers run in a pool of Ruby threads, so a slow handler no longer blocks other requests. `Spikard::App.new(workers: 32)` sets the size; the default is 16.
- PHP: the constructor of `App` takes the `ServerConfig`: `new App($config)`.
- Elixir: `Spikard.App.start_link/1` and `Spikard.App.child_spec/1` run the server under a supervisor: `{Spikard.App, app: app}`.
- Rust: `RouteBuilder::tool` marks a route as a tool for agents, with a `ToolInfo`: name, description, title and hints about the effect of a call. `App::route` refuses metadata that is not valid, and building the router fails if two routes have the same tool name. No endpoint lists or calls the tools yet.
  - `RouteTool` derives the input and output schema from the validators of the route. The input has one property for each part (`path`, `query`, `headers`, `body`), or all members side by side with `flatten_input`. Cookies, `Authorization`, configured API keys and transport headers such as `Host` are never in it. A response schema that is not of an object is put under `result`.
  - `RouteTool::map_arguments` turns the arguments of a call into the path, query, headers and body of a request. It refuses only what HTTP cannot express; the validators of the route check the rest.
  - A route is refused as a tool if its schemas have no tool form, for example a parameter of type `["integer", "null"]`, an array outside the query string, `$id` or `$anchor` in the body, or, with `flatten_input`, a name that is both a parameter and a body member. A route that takes uploaded files, by `file_params` or by a `format: binary` field of its body, and one with a path parameter that is not in its path are refused as well.
- `ServerConfig::public_routes` lists the routes that need no credentials of the server. A pattern that matches no route stops the build. A listed route with `authorization` still needs the token of the server.
- Request bodies with the `Content-Encoding` gzip or brotli are decompressed. The body limit applies to the decompressed size too, and another encoding answers 415.
- `App::start` and `Server::start` start the server and return a `ServerHandle` with the bound address, the state, `stop`, `wait` and `shutdown`.
- `ServerConfig::max_connections` limits the open connections, 20,000 by default.
- `ServerConfig::stop_accept_window_ms` keeps the listener open for a time after a stop. It is off by default without `ServerConfig::health`.
- `RouteBuilder::stream_idle_timeout_ms` sets the idle timeout of one route.
- `ServerConfig::response_validation` checks JSON responses with a 2xx status against the response schema of their route. `Off` is the default, `Log` logs a mismatch and sends the response, and `Enforce` answers with a 500 `response_validation_failed` problem. Streams are not checked.
- `ServerConfig::expose_error_details` sends the cause of a 5xx to the client. It is off by default, and the server logs a warning when it is on.
- `ServerConfig::development()` returns settings for local development, and `ServerConfig::validate()` checks a configuration without starting a server.
- `ServerConfig::websocket` and `ServerConfig::sse` hold the settings of all WebSocket and SSE routes: limits, send buffers, pings, keep-alive comments, allowed origins and subprotocols.
- The factory of a WebSocket or SSE route gets the request, a connection ID and a `Cancellation` that fires when the connection is over. An error of the factory is an ordinary problem response. `SseContext::last_event_id` lets a producer resume.
- A WebSocket handler can send at any time, from `on_open` or from a task that holds a clone of the `WebSocketSender`. `send` waits while the buffer of the connection is full, and `try_send` returns the message.
- A WebSocket handler can close the connection with its own code and reason, and `on_close` tells it once how the connection ended.
- The server pings WebSocket clients every 30 seconds. `WebSocketConfig::ping_interval_ms` sets the interval; 0 sends none.
- `SseConfig::keep_alive_ms` and `SseConfig::keep_alive_text` set the interval and the text of the keep-alive comments; an interval of 0 turns them off. `SseConfig::buffer` limits the events that wait for a slow client. The producer waits while the buffer is full.
- `WebSocketRoute::from_asyncapi`, `SseRoute::from_asyncapi` and `ChannelSchemas::from_asyncapi` check the messages of a route with the schemas of an AsyncAPI 3 channel. `receive` operations describe the messages of the client and `send` operations those of the server; a reply goes in the other direction. The client gets a 422 problem document for a message that does not match, and the connection stays open.
- The agent skill shows how to build a service in Python, TypeScript, Ruby and Rust. Its programs are regions of `examples/`, and the docs build fails when one differs.
- `ServerConfig::recorded_headers` lists the request headers that the span of a request shows. A header with credentials in the list is an error at startup.
- The span of a request has the code of the problem in `spikard.problem.code`, the cause that the client does not receive in `spikard.error.detail`, and the type of a host exception in `exception.type`. The log event of a failure has the exception type too, and a refused request logs its code at `debug` level.
- Below the span of a request, the server opens spans for authentication, each lifecycle phase with a hook, validation, dependencies and the handler, and for each JSON-RPC and gRPC call. Each WebSocket connection and each stream of server-sent events has a span until it ends, with its number of messages or events and the reason of its end.
- The server reads the W3C headers `traceparent` and `tracestate`. A request with a valid `traceparent` stays in the trace of its caller; any other request starts a new trace and is not refused. In Rust, `RequestData::trace_context` returns the trace, and `TraceContext::parse` reads the headers. The JSON form of a request that a binding receives has the key `trace_context`.
- The server records metrics through the `metrics` facade: number and duration of requests, active requests, body sizes, refusals of the rate limit and open streams, by method, route template and status. A request that ends without a response, because its client disconnected or the server aborted the connection, has the status 499 in the metrics and on its span. It records nothing unless the application installs a recorder before it builds the router. `spikard_http::telemetry::names::METRICS` has the names and the labels.
- `ServerConfig::health` turns on a liveness and a readiness endpoint, `/livez` and `/readyz` by default. They need no credentials. Readiness answers 503 after the server was told to stop, and when a check that `App::readiness_check` registered fails or takes too long. With `health`, `stop_accept_window_ms` is 1000 by default. The endpoints are off by default.
- With a gRPC service registered, the built-in server also speaks HTTP/2 without TLS on its port, to a client that starts with the HTTP/2 preface. HTTP/1.1 requests work as before. Without a gRPC service the server speaks HTTP/1.1 only. `stream_idle_timeout_ms` applies to each HTTP/2 stream, with the value of its route: a stream whose client takes no data for that long is reset, and the connection stays open. Only requests with the content type `application/grpc`, with or without a message format, are gRPC calls; a gRPC-Web request reaches its HTTP route.
- The OpenRPC document has the request and response schema of the route for a JSON-RPC method that has no schema of its own.
- Elixir: `Spikard.ResponseHeaders.set_header/3` and `set_cookie/4` add a header or a cookie to a `Spikard.Response` and return the changed response.

### Changed

- PHP projects are analysed with [Mago](https://github.com/carthage-software/mago) in place of PHPStan. `spikard init` writes `mago.toml` and a `composer analyse` script instead of `phpstan.neon` and `composer phpstan`, and `spikard doctor` runs `mago analyze` when there is a `mago.toml`; it no longer runs PHPStan.
- The rate limiter gives the IPv6 addresses of one /64 network one bucket, and an IPv4-mapped IPv6 address the bucket of its IPv4 address. `RateLimitConfig::ipv6_prefix_length` changes the length of the prefix; a length outside 1 to 128 stops the server at startup.

- `spikard validate-asyncapi` is deprecated and hidden: use `spikard validate asyncapi`. It reports the version that the document names, not always `3.0.0`.
- `spikard init` writes all files or none, and lists every existing file in its way. An existing `README.md` or `.gitignore` stays.
- The server logs one `info` event at startup, `server started`, with `server.address`, `server.port` and, when run through `App::run`, `route_count`. Route registration and SSE and WebSocket connection events moved from `info` to `debug` and use fields.
- The generated Python and Ruby routes answer with the documented status, unless the handler returns a response with its own.
- The PHP and Elixir OpenAPI generators are labelled as previews. The help of `spikard generate sql` and the MCP tool `generate_sql` say that the command is a preview and writes JSON files without handlers.
- The header of a generated file names the specification it comes from. Names from a specification are turned into safe file names.
- GraphQL introspection documents with a name that GraphQL does not allow are rejected.
- The Hex package ships its Rust sources under `native/spikard_nif/src` instead of `lib`.
- The Ruby gem no longer ships `spikard/service_http_additions.rb`, which nothing loaded and which defined methods on `Object`.
- The docs site has a generated support matrix in place of the hand-written feature parity page. For each binding it shows the tier, oldest runtime, platforms, install channel, exported features and test results. The old address redirects.
- The docs site serves an `llms.txt` generated from its navigation, and an `llms-full.txt` with the guides and one tested program each for Python, TypeScript and Ruby.
- Package READMEs and the quick start show the tested example of their language. A README links the support matrix when there is none. The new page Examples shows the other tested programs.
- `spikard init` writes current tool versions for Python, TypeScript, Ruby and PHP.
- Schema validation no longer copies a request body, unless the schema has a binary field and the body holds an uploaded file. Errors are the same as before.
- Upgraded the Rust dependencies, including `cookie` 0.18.4.
- The C ABI starts a server in the background: `spikard_app_start`, `spikard_server_stop`, `spikard_server_wait`, `spikard_server_local_addr` and `spikard_server_free` ([#250](https://github.com/Goldziher/spikard/issues/250)). `spikard_server_stop` and `spikard_server_wait` report `SpikardErrorCodeDrainTimeout` and `SpikardErrorCodeAlreadyStopped` ([#254](https://github.com/Goldziher/spikard/issues/254)).
- The new Go server API needs handler functions that the C ABI does not have yet ([#253](https://github.com/Goldziher/spikard/issues/253)). Until then the Go files are behind the build tag `spikard_server_abi`, so the default build has no `App`.
- The C# `App` calls the JSON handler functions of the C ABI. Its token is cancelled only once the server has stopped, and `Request` has no `QueryString` and no `Route` for a `RouteBuilder`. ([migration](https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/#c-application-class))
- Every package README states its support tier from ADR 0026, and the Swift, Dart, Zig, WebAssembly and Kotlin-Android packages call themselves experimental. The READMEs of WebAssembly and Kotlin-Android say that they have no server. No binding README generated from the shared template lists lifecycle hooks, WebSocket or SSE, and only the output languages of `spikard generate` list code generation.
- Swift: the package supports macOS 13 (Apple Silicon) and iOS 16. It was limited to macOS 26 before.
- The Ruby gem no longer ships `sig/service.rb`, a Ruby file among the signatures.
- A handler that fails answers the same 500 problem document in every binding. The log shows the exception: `logging` in Python, `error_log` in PHP, `warn` in Ruby.
- Ruby: `App#run` returns normally after SIGINT or SIGTERM once the open requests have their responses. An exception raised in its thread, for example by `Timeout.timeout`, stops the server at once.
- `spikard init` writes a server that listens on 127.0.0.1 in every language; the TypeScript one listened on every interface. Set `HOST` to listen on another address, for example `HOST=0.0.0.0` in a container.
- An error of `spikard generate` and its MCP tools names the place in the schema that `spikard validate` names: a line and a column, or a JSON Pointer in the new field `pointer`.
- The size of a GraphQL request body is limited by `ServerConfig::max_body_size` instead of a fixed 1 MiB; 0 turns the limit off.
- GraphQL depth, complexity and introspection rejections carry `extensions.code`: `GRAPHQL_DEPTH_LIMIT_EXCEEDED`, `GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED` and `GRAPHQL_INTROSPECTION_DISABLED`. SDL schemas report disabled introspection as an unknown field, without a code.
- The JSON form of a request that a binding receives has `headers_multi`, `claims`, `request_id` and `trace_context`. A body without a content type reaches the handler as parsed JSON instead of `null`.
- A response without a content type gets the one of its body: `text/plain; charset=utf-8` or `application/json`.
- `StaticFilesConfig` implements `Default` in Rust, so its constructor arguments are optional in the bindings, `directory` and `route_prefix` included. The server refuses to start until both are set.
- The Swagger UI and ReDoc pages load exact asset versions with integrity hashes, both from `unpkg.com`; ReDoc no longer comes from `cdn.redoc.ly`. If a Content-Security-Policy applies to the pages, allow scripts and styles from `unpkg.com`. The ReDoc page also requests a logo image from `cdn.redoc.ly` and works when that request is blocked.
- Every response carries `X-Content-Type-Options: nosniff`; it overwrites another value that a handler sets.
- With request IDs on, an inbound `x-request-id` is kept only if it is 1 to 128 characters of `A-Z a-z 0-9 . _ -` and is sent once. Any other value is replaced by a generated UUID. `ServerConfig::enable_request_id` now also covers static file, documentation and JSON-RPC routes.
- WebSocket and SSE routes answer 503 `too_many_connections` with `Retry-After` when 10,000 connections are open. `WebSocketConfig::max_connections` and `SseConfig::max_connections` change the number.
- An empty body on a route with a request schema answers 400 instead of 422.
- A panic anywhere in the request pipeline is a 500 problem with the request ID. A panic in a WebSocket handler closes the connection with code 1011, and a panic in an SSE producer ends that stream. The server logs each of them.
- `content_length_mismatch` stands for a body that does not have its declared length, also when the client closes the connection early.
- `max_body_size` applies to a whole gRPC request.
- A response that is a failure is not compressed.
- With request IDs off, the response to a failure of the server has a generated `x-request-id`, and the span of the request in the log has the same ID. A failed JSON-RPC call counts as a failure, although it answers 200. Other responses still have no ID.
- The error of `App::run` includes the cause, such as an address that is in use.
- A WebSocket connection that is silent for too long closes with code 1001 and the reason `idle timeout`. One that the server aborts at the end of a shutdown gets code 1001 and the reason `server shutdown`, unless it takes no data for half a second.
- The README and the plugin guide list the coding agents with an install command, and those that have only a manifest.
- `Response.set_cookie` percent-encodes a semicolon, a control character or a character that is not ASCII in every part of the cookie, and `=`, `,`, `"` and a space in its name.
- A request with a query string or a body that fails its schema costs less work: query values are converted without extra copies, and a small validation report is no longer serialized only to check its size limit. The results are the same.

### Fixed

- PHP: a source build through `config.m4` finds the library when `CARGO_TARGET_DIR` or `build.target-dir` is set; it failed before.
- Rust: `App::route` returns an error when a schema of `RouteBuilder::request_body`, `response_body` or `params` cannot be serialized to JSON. The route was registered with a `null` schema.
- `spikard generate` no longer names an Elixir function after a `Kernel` function, such as `raise`, which did not compile.
- The Elixir code of `spikard generate openapi` numbers function names and typespec keys that would be equal, such as those of the operations `get-user` and `get_user`. Before, both operations were clauses of one function.
- Java and Kotlin: a route can have a schema. `RouteBuilder.requestSchemaJson`, `responseSchemaJson`, `paramsSchemaJson`, `fileParamsJson` and `openrpcSpec` take JSON text or a value that Jackson serializes; every value threw a `SpikardRsException` before. Text that is not valid JSON throws one that names the parameter. ([#461](https://github.com/Goldziher/spikard/issues/461))
- `application/grpc+json` and `application/grpc-web+json` are no longer read as a JSON document. A route with a request schema answers 415 for them, as for the other gRPC content types, where it answered 400 before.
- Ruby: each platform gem holds an extension for every supported Ruby version, so `gem install spikard` compiles nothing on any of them. Before, it compiled the source gem with Rust on all but the newest one. ([#467](https://github.com/Goldziher/spikard/issues/467))
- GraphQL code generation: Python resolvers get arguments with reserved names such as `class`, the Rust generator refuses names that collide, such as `userName` and `user_name` in one type, `repeatable` stays in the emitted schema, and the Ruby schema has a `resolve_type` stub.
- Python: `spikard` depends on `annotated-types`. Without that package, `Annotated` constraints on parameters were dropped without an error. ([#458](https://github.com/Goldziher/spikard/issues/458))
- Setting a header or a cookie on a response has an effect in Ruby, Elixir, Swift and WebAssembly. It did nothing, without an error: Ruby did not have the methods that its signatures declare. ([#457](https://github.com/Goldziher/spikard/issues/457))
- Ruby: a handler can return a `Spikard::Response`. The answer was a 200 with a Ruby object description as its body.
- Python: a route with a dataclass or NamedTuple body or return type that has an optional or repeated nested dataclass no longer fails at startup with a `$defs` pointer error.
- Ruby: the body schema of a `Dry::Struct` accepts nested structs, `nil` for an optional attribute and every type of a union. It required a string for each of them.
- CLI: `spikard init --from` names the copy of the schema in the headers of the generated files, so the next `spikard generate` changes nothing.
- Python: a dataclass or NamedTuple with a field that names another type, such as `list[User]`, no longer stops `app.run()` with a schema error.
- Rust: `RequestContext::raw_query_params` returns the query on a route without a parameter schema. It was empty there.
- Go: an interrupted `cmd/setup` no longer leaves a partial library that the next run accepts. The files are extracted into a temporary directory and published when they are complete.
- Go: `cmd/setup` reads the C library from the ELF interpreter of a system binary. A glibc host with the musl package installed was taken for a musl host.
- The projects of `spikard init` for Python, TypeScript, Ruby, PHP and Elixir use the `App` of their package. They named classes and functions that the packages do not have, and the Ruby route `/echo` answered with an error. `pnpm start` finds the compiled files of the TypeScript project. ([#295](https://github.com/Goldziher/spikard/issues/295))
- `POST /asyncapi/parse` and `POST /asyncapi/validate` accept an AsyncAPI document in which the example payload of a message is an array or another value that is not an object.
- Node: `App` applies the route options `cors`, `compression`, `bodyLimit`, `requestTimeout`, `rateLimit`, `requestId`, `jwtAuth`, `apiKeyAuth`, `authorization`, `lifecycleHooks` and `openrpcSpec`, and `config` applies every camelCase setting. Check the options your application already sets: 0.17.2 and earlier ignored them without an error. A 500 response no longer contains the exception text.
- The Elixir package finds its native library on Windows. The release archive had a `lib` prefix that the package does not ask for there.
- The installation page and package READMEs name the Go module `github.com/Goldziher/spikard/packages/go`, the Kotlin artifact `dev.spikard:spikard-kotlin`, and the oldest Java and .NET versions that the packages accept.
- Query values such as `nan`, `inf` and `1e999` stay text; they became `null`. A `number` parameter with such a value is rejected with `float_parsing`.
- JSON-RPC method handlers receive the `params` of their call as the request body (`body` and `raw_body`), for single calls and for each batch item. Before, every handler received an empty object.
- JSON-RPC: `params` are validated against the request schema of the route, and its dependencies are resolved. A validation failure answers `-32602` with the problem document in `error.data`.
- JSON-RPC: the request data of a method call always has the content type `application/json`.
- A gRPC message over `max_message_size` fails with `RESOURCE_EXHAUSTED`. Hooks and logs see a 413 without `Retry-After` for a unary or server-streaming request.
- Cookies are read from every `Cookie` header of a request, not only from the first one.
- A panic in an `on_error` hook no longer fails the JSON-RPC request; the calls of a batch keep their answers.
- Generated Rust code returns `HttpResponse` and `HandlerError`. Generated Rust JSON-RPC modules do not send the cause of an internal error to the client.
- JSON-RPC method handlers can read the claims of the verified token, the request ID, the client address, the cookies and the query of their HTTP request.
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
- `ServerConfigBuilder` keeps the dependencies registered before it was cloned; the next `provide*` call dropped them.
- The same version of `spikard generate` writes the same bytes for the same input on every run and platform. The order of AsyncAPI, GraphQL, Protobuf and OpenRPC types, PHP controllers and Zod schemas changed from run to run.
- `spikard generate openapi` for TypeScript declares Zod schemas that refer to each other in a cycle; it left them out. A component that is not an object keeps its type instead of `z.unknown()`.
- `spikard generate openapi` gives a handler without an `operationId` a valid name for a path such as `/user-profiles` in Python, TypeScript and Elixir.
- `spikard generate openapi` for PHP and Elixir accepts a document with a mutual TLS scheme.
- Elixir OpenAPI routes and handlers use the same path parameter name.
- `spikard generate asyncapi` fails with an error that names the channel and the protocol when a protocol is not supported. An unknown protocol was treated as WebSocket.
- Generated Rust GraphQL resolvers that are not written yet return an error instead of panicking (#337).
- GraphQL TypeScript input types keep the spelling of their fields; `firstName` was written as `firstname`.
- GraphQL Python output no longer moves description lines that start with the word `from` or `import` into the import block.
- `spikard generate protobuf` generates `map` fields, `oneof` members, nested types and the `google/protobuf` types that a schema uses. Before, it dropped them or referred to types that it did not declare. PHP properties of a message or enum type have a default of their type. Python parameters of an optional message or enum type no longer repeat `| None`.
- `spikard generate protobuf` stops when an `--include` directory does not exist. Before, it left out the imported types without an error.
- WebSocket message content and close reasons no longer reach the logs.
- PHP: `App::run()` starts the server; the native function it calls was missing. The raw request body is no longer passed to PHP, where a body of a few MiB exceeded `memory_limit`.
- `UploadFile` keeps its `content` when it is deserialized; it was always empty. Content marked `content_encoding: "base64"` is decoded. `content` is still left out of serialized output.
- Multipart uploads that are not valid UTF-8 reach handlers intact: `content` is base64 and `content_encoding` is `"base64"`. Before, depending on the route, `content` was lossy text, a `<binary data, N bytes>` marker, or base64 without the flag.
- `config.m4`, used by the PIE source-build fallback, skipped the cargo build because it tested a variable PHP never sets. It now runs the build, copies `libspikard_php` (it named `libspikard-php_php` before) to `modules/spikard_php.so`, and no longer links an empty module over it.
- The Java binding looks up `spikard_upload_file_content` when it loads; the C library now exports it.
- A Java handler that throws or returns null is logged through `System.Logger` and answered with a 500 problem document. Before, the exception was lost.
- The Go `cmd/setup` command requests the archive names a release publishes, and a release publishes the checksum file it needs. It names the supported platforms when yours has no prebuilt library.
- Node: a value that a zod refinement rejects gets a 422 problem response.
- Node: `intoRouter()` no longer throws, `contentType` is set, and a handler error answers a problem document.
- Node, PHP, Ruby and Elixir: the generated native code returns an error of the host language where it panicked, for example when the Tokio runtime cannot be built. PHP rejects an OpenAPI security scheme with an unknown `type` when it parses the configuration.
- PHP: a source build through `config.m4` compiles the extension code; it built an empty library before.
- PHP: a response array whose `content` is `null` keeps its status and headers; `App` sent the array as the body of a 200 before.
- Python: the schema derived from a dataclass states the types of its `str`, `int`, `float` and `bool` fields, so a body with a value of the wrong type gets a 422.
- Ruby: `Spikard::App` works without the `dry-struct` gem. Install and require it only to use `Dry::Struct` bodies.
- Ruby: `Spikard::Header.new` accepts `default:`; every call with a default raised an error.
- Ruby: `add_route` accepts a `Method` object as the handler.
- Ruby: an optional keyword of a handler keeps its default when the request leaves it out; it was required before. A converter in the path, as in `{id:int}`, now applies.
- Ruby: a handler can return an Array. A `Dry::Struct` is converted wherever it appears in the response, also inside an Array, a Hash or the `content` of a response envelope.
- Go: stopping a server no longer deadlocks, a bind failure is returned, and registering a route no longer leaks its path. `errors.As` tells an app error, a schema error and a GraphQL error apart.
- Zig: `@import("spikard").App` compiles. It registers routes with Zig handlers, and `route`, the verb methods and `run` return error unions.
- Zig: the `RouteBuilder` methods that take a JSON schema or an OpenRPC document compile when they are called.
- Swift: `App.config(host:port:)` takes effect.
- Swift: the release library targets macOS 13, as `Package.swift` says; it needed macOS 14 before.
- Dart: `App.run()` starts the server. It panicked on a blocking lock before.
- The server reads and validates the body of a DELETE request. Before, handlers received no body, and a route with a body schema always answered 422.
- `spikard generate openapi`: Python routes take the body of a DELETE operation. TypeScript reports a body on a GET, HEAD or OPTIONS operation and leaves it out, because `App` refuses such a route.
- Python: `async def` handlers run as tasks on one event loop that the application owns. Before, each waiting request held a thread. A request that times out, or whose client disconnects, now cancels the task of its handler.
- Node: an error thrown through `@spikard/node` has the properties that `index.d.ts` declares.
- Elixir: every request runs its handler in a process of its own. Requests to one route run at the same time, and a handler that throws, exits or is killed gives a 500 problem response instead of a request that hangs. A request that times out or whose client goes away ends the process of its handler.
- Elixir: a running server no longer occupies a dirty scheduler.
- Internal errors of the CLI carry a hint, and the text of an error about an unreadable schema names the file.
- An optional query, header or cookie parameter with the same name as a typed placeholder is no longer required.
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
- While a WebSocket handler runs `on_message`, the server reads ahead, so that a client that leaves is seen. It stops after 64 messages, or with the message that brings them to 256 KiB or more. Once it has seen the client leave, each call for what that client had sent has one second, unless the handler closed the connection itself. A close frame behind that limit is not seen until the handler returns or the idle timeout ends the connection.
- Binary WebSocket messages reach the handler. The server sent them back to the client before.
- `validate_message` and `POST /asyncapi/validate` follow a `$ref` inside a message schema, a channel that is a `$ref`, and a reference to a name with an escaped slash, such as `#/channels/orders~1new/messages/NewOrder`.
- `validate_message` and `POST /asyncapi/validate` return an error for a message whose `$ref` points to nothing. Before, every payload was valid.
- Homebrew: a release candidate no longer replaces the stable formula, and the macOS bottle is built for macOS 15 and later.
- The OpenAPI document lists every method of a path. Before, it had only the method of the last route with that path.
- `StaticFilesConfig.index_file` set to `false` turns the index page of a directory off. Before, the server sent `index.html` anyway.
- The scheme of a JWT `Authorization` header is read without regard to case, so `bearer` works like `Bearer`.
- Cookies that a client sends in more than one `Cookie` header, as HTTP/2 allows, all reach validation and the handler.
- A GraphQL schema built from SDL resolves the fields of a root type that has another name, such as `schema { query: RootQuery }`.
- A second stop signal could let `Server::run` return `Ok(())` although it had just aborted open connections. It now returns `ServerError::DrainTimeout` with their number.

### Internal

- The table of skipped fixtures in the support matrix says whether a suite has no test for a fixture, skips it at run time or passes it without a check. ([#222](https://github.com/Goldziher/spikard/issues/222))
- `spikard-core`, `spikard-http` and `spikard` warn on a public item without documentation, and the Rust doc examples of `spikard-core` and `spikard-http` that were fenced `ignore` are now compiled. Examples of items that no other crate can reach are removed. ([#178](https://github.com/Goldziher/spikard/issues/178))
- The C# e2e fixture server implements the `IAsyncLifetime` of xUnit v3, which returns `ValueTask`. The suite did not compile.
- A pull request fails when a registry has no package with the name that `spikard init` writes as a dependency. The exact version is checked after a release. ([#469](https://github.com/Goldziher/spikard/issues/469))
- The Kotlin e2e suite starts a server through the `spikard-kotlin` package and no longer uses the mock server.
- The PHP and C# test apps no longer start the mock server, and the unbuilt C# suite that sent requests to it is gone.
- The tier check counts the C smoke test, together with the Go and C# suites, for the C ABI.
- Every fixture with an `http` block must have a `behaviour`, which says what the handler does: `echo`, `fixed`, `raise`, `sleep`, `stream`, `record_hook` or `read_dependency`. `fixtures/schema.json` rejects any other value.
  - `expected_response` is read by the test assertion only. The generated harnesses no longer return it, so they no longer pass on responses the framework never produced.
  - A fixture that needs a feature outside its `handler` block names it in `features`.
  - `request_timeout.sleep_ms` is gone; use the `sleep` behaviour.
  - `handler.middleware` accepts known settings only; a misspelled one stops generation.
  - Generation fails when a binding has no API for a fixture and `crates/spikard-e2e-http/binding-gaps.json` does not record the gap. It also fails when a fixture left out for a recorded gap would pass on the 404 of an unknown path.
  - A generated harness exits with the list of failures if a route it is expected to register is refused.
- Every e2e suite now fails when it collects or skips a different number of tests than `fixtures/skips.toml` expects, or when its toolchain is missing. That file holds every skip with its reason, and the number of fixtures per category: change it together with the fixtures.
- `alef sync-versions` updates the version of the Kotlin package, which stayed at 0.17.0-rc.11.
- The PHP AsyncAPI test app loads the fixture files that Spikard generates.
- Removed the leftover `packages/go/v5` module, which contained no Go files.
- The changelog has the headings Breaking, Added, Changed, Fixed and Internal, and each breaking change links its migration section. A check enforces both.
- Upgraded alef to 1.1.0 (from 1.0.3).
- CI runs the Rust tests with cargo-nextest and fails when a test that cargo lists did not run. One job builds the C library for the Go, Java, C#, Kotlin and Zig jobs.
- `spikard-graphql` has a version of its own. It equals the workspace version while that is 0.x, and stays below 1.0 after that.

## [0.18.0] - 2026-12-24

Moves the code generator to alef 1.0 and regenerates every binding, E2E suite and test app.

### Breaking

- Minimum supported versions raised: Python 3.11, Ruby 3.3, PHP 8.3, Elixir 1.17, Go 1.27, Dart 3.13, macOS 26, Zig 0.17, Rust 1.99. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#minimum-versions))
- RFC 9457 error `type` URIs moved from `https://spikard.dev/errors/<name>` to `https://goldziher.github.io/spikard/errors/<name>`. Clients that match on `type` must update. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#problem-detail-types))
- JWT authentication with an empty secret now answers 500 `Invalid JWT configuration`; jsonwebtoken 12 rejects empty HMAC keys. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#empty-jwt-secrets))
- Java and C# trait-bridge write-back methods return the updated value instead of `void`. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#write-back-methods))
- Elixir returns structs with defaults as `%Module.Type{}` and internally tagged enums as string-keyed maps. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#elixir-structs-and-enums))
- Node, WASM and Ruby report an object as busy if a synchronous method is called while an async call holds it. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#concurrent-calls-on-one-object))
- The C ABI and JNI, and the bindings built on them, run async work and host callbacks on library threads. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#callback-threads))
- A Python async call in a child forked after the parent used the runtime raises `RuntimeError`. ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#python-after-a-fork))
- The Swift binding no longer exposes `ProblemDetails`: alef cannot generate its flattened extension map ([xberg-io/alef#1234](https://github.com/xberg-io/alef/issues/1234)). ([migration](https://goldziher.github.io/spikard/migration/v0.17-to-v0.18/#swift-problem-details))

### Changed

- Python option enums subclass `StrEnum`.
- Documentation moved to <https://goldziher.github.io/spikard/>; the project no longer owns `spikard.dev`.
- Upgraded the Rust dependencies across major versions: `jsonschema` 0.67, `jsonwebtoken` 12, `serde-saphyr` 3, `scythe-core` 0.22, `jiff` 1, `lru` 0.19.

### Internal

- Regenerated with alef 1.0.3 (from 0.109.0).
- The Homebrew smoke tests moved from shell scripts to bats suites.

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
