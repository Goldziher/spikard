# Handler API

This page specifies the shape that the Python, Node, Ruby, PHP and Elixir bindings share: how an application registers
a route, what a handler receives and what it may return. The names follow the idioms of each language.

The specification is the target for 1.0.0, and the bindings do not match all of it yet. Every rule and every row has a
status:

- **available**: every binding in the table works this way.
- **planned**: at least one binding does not. The linked issue tracks the change, and
  [Names today](#names-today) shows what to write until it lands.

Python, Node and Ruby are planned as Tier 1 for 1.0.0, PHP and Elixir as Tier 2. A Tier 2 binding gets no hooks,
dependency injection, streams, SSE or WebSocket, which the table shows as "none".

## Names

| Concept | Python | Node | Ruby | PHP | Elixir | Status |
| --- | --- | --- | --- | --- | --- | --- |
| GET route | `@app.get(path)` | `app.get(path, options?, handler)` | `app.get(path) { }` | `$app->get($path, $handler)` | `App.get(app, path, handler)` | available |
| Declared body | parameter annotation or `Body` | `{ body: schema }` | `body: Type` | `body: Type::class` | `body: schema` | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| Any method | `@app.route(method, path)` | `app.route(method, path, options, handler)` | `app.route(method, path) { }` | `$app->route($method, $path, $handler)` | `App.route(app, method, path, handler)` | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| Route middleware | `middleware={...}` | `{ middleware: { ... } }` | `middleware: { ... }` | `middleware: [...]` | `middleware: [...]` | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| Server configuration | `App(config)` | `new App({ config })` | `App.new(config: config)` | `new App($config)` | `App.new(config: config)` | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| Request object | parameter annotated `Request` | the argument | the last positional argument | parameter typed `Request` | the argument, a `Spikard.Request` | planned ([#232](https://github.com/Goldziher/spikard/issues/232)) |
| Path and query | `path_params`, `query_params` | `params`, `query` | `path_params`, `query_params` | `pathParams()`, `queryParams()` | `path_params`, `query_params` | planned ([#232](https://github.com/Goldziher/spikard/issues/232)) |
| Headers and cookies | `headers`, `cookies` | `headers`, `cookies` | `headers`, `cookies` | `headers()`, `cookies()` | `headers`, `cookies` | planned ([#232](https://github.com/Goldziher/spikard/issues/232)) |
| Parsed body | `request.body` | `request.body` | `request.body` | `$request->body()` | `Request.body(request)` | planned ([#232](https://github.com/Goldziher/spikard/issues/232)) |
| Raw body | `request.raw_body` (`bytes`) | `request.rawBody` (`Buffer`) | `request.raw_body` (ASCII-8BIT) | `$request->rawBody()` | `request.raw_body` | planned ([#232](https://github.com/Goldziher/spikard/issues/232)) |
| Response | `Response(...)` | `new Response(...)` | `Spikard::Response.new(...)` | `new Response(...)` | `%Spikard.Response{}` | planned ([#233](https://github.com/Goldziher/spikard/issues/233)) |
| Lifecycle hook | `@app.on_request` | `app.onRequest(hook)` | `app.on_request { }` | none | none | planned ([#235](https://github.com/Goldziher/spikard/issues/235)) |
| Dependency | `app.provide(name, value)` | `app.provide(name, value)` | `app.provide(name, value)` | none | none | planned ([#236](https://github.com/Goldziher/spikard/issues/236)) |
| SSE route | `@app.sse(path)` | `app.sse(path, handler)` | `app.sse(path) { }` | none | none | planned ([#237](https://github.com/Goldziher/spikard/issues/237)) |
| WebSocket route | `@app.websocket(path)` | `app.websocket(path, handler)` | `app.websocket(path) { }` | none | none | planned ([#238](https://github.com/Goldziher/spikard/issues/238)) |
| Startup and shutdown | `@app.on_startup`, `@app.on_shutdown` | `app.onStartup(fn)`, `app.onShutdown(fn)` | `app.on_startup { }`, `app.on_shutdown { }` | `$app->onStartup($fn)`, `$app->onShutdown($fn)` | `App.on_startup(app, fun)`, `App.on_shutdown(app, fun)` | planned ([#240](https://github.com/Goldziher/spikard/issues/240)) |
| Start without blocking | `app.start()` | `await app.start()` | `app.start` | `$app->start()` | `App.start_link(app: app)` | planned ([#240](https://github.com/Goldziher/spikard/issues/240)) |
| Run until stopped | `app.run()` | `await app.run()` | `app.run` | `$app->run()` | `App.run(app)` | available |
| Test client | `TestClient.from_app(app)` | `await TestClient.fromApp(app)` | `Spikard::TestClient.from_app(app)` | `TestClient::fromApp($app)` | `Spikard.TestClient.from_app(app)` | planned ([#239](https://github.com/Goldziher/spikard/issues/239)) |

## Names today

The bindings use these names for the planned rows above that have a counterpart today.

| Concept | Python | Node | Ruby | PHP | Elixir |
| --- | --- | --- | --- | --- | --- |
| Declared body | parameter annotation or `Body` | `{ body: schema }` | `body: Type` | `$app->post($path, Type::class, $handler)` | `RouteBuilder.request_schema_json(builder, json)` |
| Any method | `@app.route(path, method)` | `app.registerRoute(method, path, options, handler)` | `app.route(path, method: method) { }` | `$app->route($builder, $dtoClass, $handler)` | `App.route(app, builder, handler)` |
| Route middleware | `middleware={...}` | one route option for each setting, such as `{ cors }` | `middleware: { ... }` | `$options`, the last argument | setters of `RouteBuilder` |
| Server configuration | `App(config)` | `app.config(config)` | `App.new(config)` | `$app->config($config)` | `App.config(app, config)` |
| Request object | none | the argument | a Hash, with `register_route(builder, handler)` | an array, with `registerRoute($builder, $handler)` | the argument, a `Spikard.Request` |
| Path and query | one parameter for each value | `params`, `query` | one keyword for each value | `path_params` and `query_params` of the array | `path_params`, `query_params` |
| Headers and cookies | `Header()` and `Cookie()` parameters | `headers`, `cookies` | `headers` and `cookies` of the Hash | `headers` and `cookies` of the array | `headers`, `cookies` |
| Parsed body | the parameter that declares it | `request.body` | the first positional argument | the argument, an object of the DTO class | `request.body` |
| Raw body | none | none | `raw_body` of the Hash, a list of integers | none | `request.raw_body` |
| Response | `Response(content, status_code, headers)` | `{ statusCode, content, headers }` | `{ status_code:, content:, headers: }` | array with `status_code`, `content` and `headers` | `%Spikard.Response{}` with JSON text as `content`, or a map |

In Python and Ruby, the parameters of the handler decide what it receives. Apart from the body and the marked header and
cookie parameters, a parameter with the name of a path parameter gets that value, and any other one gets the query
value of its name. A PHP handler that a verb method registers receives the declared body only.

## Rules

| Rule | Status |
| --- | --- |
| The package root exports one `App`. A second, low-level `App` is not public. | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| Registration takes the path, then the options, then the handler. PHP and Elixir take the handler before the options. | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| Request header names are lower case. | available |
| A plain return value is a 200 JSON response. A string is a JSON string, not text. | planned ([#233](https://github.com/Goldziher/spikard/issues/233)) |
| Host bytes are a 200 `application/octet-stream` response. Elixir is the exception: it cannot tell text from bytes, so a returned binary is a JSON string. | planned ([#233](https://github.com/Goldziher/spikard/issues/233)) |
| A handler that returns nothing answers 204 without a body. | planned ([#233](https://github.com/Goldziher/spikard/issues/233)) |
| A response header with a list of values is sent once for each value. | planned ([#233](https://github.com/Goldziher/spikard/issues/233)) |
| An exception in a handler is a 500 response, and the server keeps running. | available |
| The 500 response is a problem document of the same form in every binding. | planned ([#234](https://github.com/Goldziher/spikard/issues/234)) |

### Methods with a body

| Methods | Declared body | Status |
| --- | --- | --- |
| POST, PUT, PATCH | accepted | available |
| DELETE | accepted | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |
| GET, HEAD, OPTIONS, TRACE, CONNECT | registration error | planned ([#231](https://github.com/Goldziher/spikard/issues/231)) |

The server does not read the body of a DELETE request yet, so no binding passes one to the handler. Node accepts
`body` for every method, and Ruby for DELETE, but the server then checks an empty body: a schema for an object rejects
every request with a 422. Python reads a parameter with a class as its annotation from the query on every method but
POST, PUT and PATCH.

### Return values today

| The handler returns | Python, Ruby, PHP | Node | Elixir |
| --- | --- | --- | --- |
| a response, in the form shown above | used as given | used as given | used as given |
| another value | 200 with the value as JSON | not supported | not supported |
| nothing | 200 with an empty body | 500 | 500 |

A string as the content of a response is sent as it is, without JSON quotes. No binding adds a `Content-Type` header to
the response of a handler: set it in the headers of the response.

## Differences that stay

These follow from the host languages and are not gaps:

- **Node**: the specified `request.body` follows `JSON.parse`, so an integer above 2<sup>53</sup> loses precision. The
  specified `request.rawBody` is exact.
- **Elixir**: a binary is both text and bytes, so a handler has to say when it returns bytes.
- **PHP**: one process answers one request at a time.

## Minimum runtimes

| Binding | Minimum | Manifest |
| --- | --- | --- |
| Python | 3.11 | `packages/python/pyproject.toml` |
| Node | 22 | `crates/spikard-node/package.json` |
| Ruby | 3.3 | `packages/ruby/spikard.gemspec` |
| PHP | 8.3 | `composer.json`, `packages/php/composer.json` |
| Elixir | 1.17 | `packages/elixir/mix.exs` |

## See also

- [Requests & Responses](../guides/requests.md) has examples of handlers.
- [ADR 0029](../adr/0029-adopt-one-handler-contract-and-one-rfc-9457-error-model.md) records the handler contract.
- [ADR 0026](../adr/0026-tier-the-language-bindings-for-v1-0-0.md) records the tiers.
