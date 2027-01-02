# Observability

The Rust server records a `tracing` span for every request and its steps, and metrics through the `metrics` facade. It installs no subscriber and no recorder, so it records nothing until your application does.

The names on this page come from [`telemetry::names`](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/src/telemetry/names.rs), and a check compares the two. [ADR 0038](../adr/0038-scope-observability-for-v1-0-0.md) makes them part of the stable surface from 1.0.0. Until then they can change.

## Receive the signals

In Rust, install both before you run the application:

- **Spans.** Install a `tracing` subscriber, for example with `tracing_subscriber::fmt::init()`. An OpenTelemetry layer of your choice works too: the request span has the fields `otel.name` and `otel.kind` for it.
- **Metrics.** Install a recorder of the [`metrics`](https://docs.rs/metrics) facade, such as a Prometheus exporter. The server looks for it once, when it builds the router.

The language bindings cannot install a subscriber or a recorder. Spikard has no OTLP exporter yet ([#205](https://github.com/Goldziher/spikard/issues/205)), and the bindings cannot register a log sink yet ([#206](https://github.com/Goldziher/spikard/issues/206)).

## Log sink

A Rust application that wants the events in a logging system of its own, and no `tracing` subscriber, calls `spikard_http::telemetry::log_sink::install` before it runs. The function installs the subscriber of the process and hands each event of the Spikard crates to your function, as a `LogRecord` with the level, the target, the message, the other fields and the request ID. It fails when the process already has a subscriber. Nothing calls it for you.

- **Level.** `LogSinkConfig::min_level` is `Info` by default. A less severe event is not built. Records that belong to a request with an ID carry it at every minimum level.
- **Queue.** The function of the application runs on a thread of its own, and events wait for it in a queue of `LogSinkConfig::queue_capacity`, 1024 by default. A slow function never holds up a request.
- **Drop policy.** When the queue is full, the new event is dropped and the waiting ones are kept. `LogSinkHandle::dropped_events` counts the dropped events.
- **Shutdown.** The events that still wait when the process ends are lost.

The fields of a record hold the cause of a failure, which the client does not receive. Treat the records like any server log.

## Spans of a request

The request span has the target `spikard_http::request`, the value of `names::REQUEST_TARGET`, and the level `info`. The other spans are below it, and each one exists only when the request uses its step:

- `http.server.request`
    - `spikard.auth`
    - `spikard.hook`, one for each lifecycle phase that has a hook
    - `spikard.validation`
    - `spikard.dependencies`
    - `spikard.handler`
    - `spikard.jsonrpc.call`, one for each call, with the spans of its steps below it
    - `spikard.grpc.call`
    - `spikard.sse.connection`
    - `spikard.websocket.connection`

The connection span of server-sent events or of a WebSocket stays open until the connection ends, and the request span
closes after it. Another streamed response body has no connection span, so its request span can close before the body
ends.

## Spans

| Name | Covers | Fields |
| --- | --- | --- |
| `http.server.request` | One request, from the request ID to the head of the response | `otel.name`, `otel.kind`, `http.request.method`, `http.route`, `url.path`, `http.request.id`, `trace_id`, `http.request.headers`, `http.response.status_code`, `http.server.request.duration_ms`, `error.type`, `spikard.problem.code`, `spikard.error.detail`, `exception.type` |
| `spikard.auth` | The check of the credentials | `spikard.auth.scheme` |
| `spikard.hook` | The hooks of one lifecycle phase | `spikard.hook.phase` |
| `spikard.validation` | The validation of the parameters and the body | `spikard.validation.error_count` |
| `spikard.dependencies` | The resolution of the dependencies of a route | `spikard.dependencies.count` |
| `spikard.handler` | The call of the handler | `code.function.name` |
| `spikard.jsonrpc.call` | One call of a JSON-RPC request | `rpc.system`, `rpc.method`, `rpc.jsonrpc.error_code` |
| `spikard.grpc.call` | One gRPC call. gRPC is a preview in the Rust crates only | `rpc.system`, `rpc.service`, `rpc.method`, `rpc.grpc.status_code` |
| `spikard.sse.connection` | A stream of server-sent events, until it ends | `spikard.connection.id`, `spikard.connection.events`, `spikard.connection.end` |
| `spikard.websocket.connection` | A WebSocket connection, until it closes | `spikard.connection.id`, `spikard.connection.messages_received`, `spikard.connection.messages_sent`, `websocket.close.code`, `spikard.connection.end` |

A field is absent when it has no value. gRPC is a preview in the Rust crates only, behind the `unstable-grpc` feature.

## Fields

The labels of the metrics are fields of this table too.

| Name | Holds |
| --- | --- |
| `otel.name` | The method and the route template, which an OpenTelemetry layer uses as the span name |
| `otel.kind` | `server`, which an OpenTelemetry layer uses as the kind of the span |
| `http.request.method` | The method, or `_OTHER` for one that HTTP does not define |
| `http.route` | The template of the matched route, such as `/users/{id}` |
| `url.path` | The path of the request, without the query string |
| `http.response.status_code` | The status of the response, or 499 without a response |
| `http.server.request.duration_ms` | The milliseconds until the head of the response |
| `http.request.id` | The ID of the request, also when the client does not receive it |
| `http.request.headers` | The headers that `ServerConfig::recorded_headers` lists |
| `trace_id` | The ID of the distributed trace |
| `error.type` | The type of the host exception or the code of the problem, for a 5xx response. Without either, the status code, such as `500` |
| `spikard.error.detail` | The cause of a failure. The client receives it only for a 5xx response with `ServerConfig::expose_error_details`, which is off by default |
| `spikard.problem.code` | The code of the problem document |
| `exception.type` | The type of the exception that the host language raised |
| `spikard.validation.error_count` | The number of failures that the validation found |
| `spikard.dependencies.count` | The number of dependencies that the route declares |
| `spikard.hook.phase` | The lifecycle phase of the hooks |
| `code.function.name` | The name of the handler |
| `spikard.auth.scheme` | The authentication scheme, never a credential |
| `rpc.system` | `jsonrpc` or `grpc` |
| `rpc.service` | The name of the gRPC service. gRPC is a preview in the Rust crates only |
| `rpc.method` | The name of the called method |
| `rpc.jsonrpc.error_code` | The error code of a JSON-RPC call that failed |
| `rpc.grpc.status_code` | The status code of a gRPC call |
| `spikard.connection.id` | The number of a WebSocket or server-sent events connection |
| `spikard.connection.events` | The number of events that were sent on the connection |
| `spikard.connection.end` | Why the connection ended |
| `spikard.connection.messages_received` | The number of messages that the client sent |
| `spikard.connection.messages_sent` | The number of messages that the server sent |
| `websocket.close.code` | The code of the WebSocket close frame, never its reason |
| `spikard.http.status_class` | The class of the status, such as `2xx` |
| `spikard.stream.kind` | `sse`, `websocket` or `body` |

A span shows the request headers in `recorded_headers` only. [Request spans](../guides/configuration.md#request-spans) has the default list and the headers that the server refuses to record.

## Metrics

The unit is in [UCUM](https://ucum.org/) notation.

| Name | Kind | Unit | Labels | Counts |
| --- | --- | --- | --- | --- |
| `http.server.request.duration` | histogram | `s` | `http.request.method`, `http.route`, `spikard.http.status_class`, `http.response.status_code` | The time until the head of the response, or until the request ended without one |
| `spikard.http.requests` | counter | `{request}` | `http.request.method`, `http.route`, `spikard.http.status_class`, `http.response.status_code` | The number of requests, also of those that ended without a response |
| `http.server.active_requests` | gauge | `{request}` | `http.request.method` | The number of requests that wait for the head of their response |
| `http.server.request.body.size` | histogram | `By` | `http.request.method`, `http.route`, `spikard.http.status_class` | The bytes the server read from request bodies, which can be less than their size |
| `http.server.response.body.size` | histogram | `By` | `http.request.method`, `http.route`, `spikard.http.status_class` | The bytes of response bodies, counted when a body ends or is dropped, which can be less than their size |
| `spikard.rate_limit.rejections` | counter | `{request}` | `http.route` | The number of requests and calls that the rate limit refused |
| `spikard.streams.active` | gauge | `{stream}` | `http.route`, `spikard.stream.kind` | The number of open streams and connections |

The module also has three fixed values. The last two stand in for input of a client, so that the number of series stays bounded:

| Value | Stands for |
| --- | --- |
| `spikard_http::request` | The target of the request span, for the filter of a subscriber |
| `_OTHER` | A method that HTTP does not define, or one that no route or service has |
| `_unmatched` | The route of a request that no route matches |

## Trace context

The server reads the W3C headers `traceparent` and `tracestate`. [Trace context](../guides/configuration.md#trace-context) describes how a Rust handler reads and forwards them.

## Health endpoints

Set `ServerConfig::health` to serve a liveness endpoint at `/livez` and a readiness endpoint at `/readyz`. They are off by default, and a client needs no credentials for them. Readiness answers 503 before the server takes requests, after it was told to stop, and when a check fails. In Rust, register a check with `App::readiness_check`. See [Configuration](../guides/configuration.md) for the paths and the time limit.
