//! The names of every span, span field and metric that the server records.
//!
//! The code that records them takes its names from here, and so does the test of the documentation. A name comes from the
//! OpenTelemetry semantic conventions when they have one, and starts with `spikard.` when they do not.

/// A span that the server opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct SpanName {
    /// The name of the span
    pub name: &'static str,
    /// What the span covers
    pub description: &'static str,
}

/// A field of a span or of a log event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct FieldName {
    /// The name of the field
    pub name: &'static str,
    /// What the field holds
    pub description: &'static str,
}

/// How a metric counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum MetricKind {
    /// A number that only grows
    Counter,
    /// A number that grows and shrinks
    Gauge,
    /// A distribution of values
    Histogram,
}

/// A metric that the server records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct MetricName {
    /// The name of the metric
    pub name: &'static str,
    /// The unit in UCUM notation
    pub unit: &'static str,
    /// How the metric counts
    pub kind: MetricKind,
    /// The names of the labels
    pub labels: &'static [&'static str],
    /// What the metric counts
    pub description: &'static str,
}

macro_rules! spans {
    ($($constant:ident = $name:literal, $description:literal;)+) => {
        $(
            #[doc = $description]
            pub const $constant: SpanName = SpanName { name: $name, description: $description };
        )+

        /// Every span that the server opens
        pub const SPANS: &[SpanName] = &[$($constant),+];
    };
}

macro_rules! fields {
    ($($constant:ident = $name:literal, $description:literal;)+) => {
        $(
            #[doc = $description]
            pub const $constant: FieldName = FieldName { name: $name, description: $description };
        )+

        /// Every field of the spans, and the labels of the metrics
        pub const FIELDS: &[FieldName] = &[$($constant),+];
    };
}

macro_rules! metrics {
    ($($constant:ident = $name:literal, $unit:literal, $kind:ident, [$($label:ident),*], $description:literal;)+) => {
        $(
            #[doc = $description]
            pub const $constant: MetricName = MetricName {
                name: $name,
                unit: $unit,
                kind: MetricKind::$kind,
                labels: &[$($label.name),*],
                description: $description,
            };
        )+

        /// Every metric that the server records
        pub const METRICS: &[MetricName] = &[$($constant),+];
    };
}

/// The target of the request span, for the filter of a subscriber.
pub const REQUEST_TARGET: &str = "spikard_http::request";

/// The value of a method label or field for a method that HTTP does not define, or that no route or service has.
pub const OTHER_METHOD: &str = "_OTHER";

/// The route label of a request that no route matches.
pub const UNMATCHED_ROUTE: &str = "_unmatched";

spans! {
    REQUEST_SPAN = "http.server.request", "One request, from the request ID to the head of the response";
    VALIDATION_SPAN = "spikard.validation", "The validation of the parameters and the body";
    DEPENDENCIES_SPAN = "spikard.dependencies", "The resolution of the dependencies of a route";
    HOOK_SPAN = "spikard.hook", "The hooks of one lifecycle phase";
    HANDLER_SPAN = "spikard.handler", "The call of the handler";
    AUTH_SPAN = "spikard.auth", "The check of the credentials";
    JSONRPC_CALL_SPAN = "spikard.jsonrpc.call", "One call of a JSON-RPC request";
    GRPC_CALL_SPAN = "spikard.grpc.call", "One gRPC call";
    SSE_CONNECTION_SPAN = "spikard.sse.connection", "A stream of server-sent events, until it ends";
    WEBSOCKET_CONNECTION_SPAN = "spikard.websocket.connection", "A WebSocket connection, until it closes";
}

fields! {
    OTEL_NAME = "otel.name", "The method and the route template, which an OpenTelemetry layer uses as the span name";
    OTEL_KIND = "otel.kind", "`server`, which an OpenTelemetry layer uses as the kind of the span";
    HTTP_REQUEST_METHOD = "http.request.method", "The method, or `_OTHER` for one that HTTP does not define";
    HTTP_ROUTE = "http.route", "The template of the matched route, such as `/users/{id}`";
    URL_PATH = "url.path", "The path of the request, without the query string";
    HTTP_RESPONSE_STATUS_CODE = "http.response.status_code", "The status of the response, or 499 without a response";
    REQUEST_DURATION_MS = "http.server.request.duration_ms", "The milliseconds until the head of the response";
    HTTP_REQUEST_ID = "http.request.id", "The ID of the request, also when the client does not receive it";
    HTTP_REQUEST_HEADERS = "http.request.headers", "The headers that `ServerConfig::recorded_headers` lists";
    TRACE_ID = "trace_id", "The ID of the distributed trace";
    ERROR_TYPE = "error.type", "The type of the host exception or the code of the problem, for a 5xx response";
    ERROR_DETAIL = "spikard.error.detail", "The cause of a failure, which the client does not receive";
    PROBLEM_CODE = "spikard.problem.code", "The code of the problem document";
    EXCEPTION_TYPE = "exception.type", "The type of the exception that the host language raised";
    VALIDATION_ERROR_COUNT = "spikard.validation.error_count", "The number of failures that the validation found";
    DEPENDENCY_COUNT = "spikard.dependencies.count", "The number of dependencies that the route declares";
    HOOK_PHASE = "spikard.hook.phase", "The lifecycle phase of the hooks";
    CODE_FUNCTION_NAME = "code.function.name", "The name of the handler";
    AUTH_SCHEME = "spikard.auth.scheme", "The authentication scheme, never a credential";
    RPC_SYSTEM = "rpc.system", "`jsonrpc` or `grpc`";
    RPC_SERVICE = "rpc.service", "The name of the gRPC service";
    RPC_METHOD = "rpc.method", "The name of the called method";
    JSONRPC_ERROR_CODE = "rpc.jsonrpc.error_code", "The error code of a JSON-RPC call that failed";
    GRPC_STATUS_CODE = "rpc.grpc.status_code", "The status code of a gRPC call";
    CONNECTION_ID = "spikard.connection.id", "The number of a WebSocket or server-sent events connection";
    CONNECTION_EVENTS = "spikard.connection.events", "The number of events that were sent on the connection";
    CONNECTION_END = "spikard.connection.end", "Why the connection ended";
    MESSAGES_RECEIVED = "spikard.connection.messages_received", "The number of messages that the client sent";
    MESSAGES_SENT = "spikard.connection.messages_sent", "The number of messages that the server sent";
    WEBSOCKET_CLOSE_CODE = "websocket.close.code", "The code of the WebSocket close frame, never its reason";
    HTTP_STATUS_CLASS = "spikard.http.status_class", "The class of the status, such as `2xx`";
    STREAM_KIND = "spikard.stream.kind", "`sse`, `websocket` or `body`";
}

metrics! {
    REQUEST_DURATION = "http.server.request.duration", "s", Histogram,
        [HTTP_REQUEST_METHOD, HTTP_ROUTE, HTTP_STATUS_CLASS, HTTP_RESPONSE_STATUS_CODE],
        "The time until the head of the response, or until the request ended without one";
    REQUESTS = "spikard.http.requests", "{request}", Counter,
        [HTTP_REQUEST_METHOD, HTTP_ROUTE, HTTP_STATUS_CLASS, HTTP_RESPONSE_STATUS_CODE],
        "The number of requests, also of those that ended without a response";
    ACTIVE_REQUESTS = "http.server.active_requests", "{request}", Gauge,
        [HTTP_REQUEST_METHOD],
        "The number of requests that wait for the head of their response";
    REQUEST_BODY_SIZE = "http.server.request.body.size", "By", Histogram,
        [HTTP_REQUEST_METHOD, HTTP_ROUTE, HTTP_STATUS_CLASS],
        "The size of the request bodies";
    RESPONSE_BODY_SIZE = "http.server.response.body.size", "By", Histogram,
        [HTTP_REQUEST_METHOD, HTTP_ROUTE, HTTP_STATUS_CLASS],
        "The size of the response bodies, counted when a body ends";
    RATE_LIMIT_REJECTIONS = "spikard.rate_limit.rejections", "{request}", Counter,
        [HTTP_ROUTE],
        "The number of requests and calls that the rate limit refused";
    ACTIVE_STREAMS = "spikard.streams.active", "{stream}", Gauge,
        [HTTP_ROUTE, STREAM_KIND],
        "The number of open streams and connections";
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_two_entries_have_the_same_name() {
        let spans: HashSet<_> = SPANS.iter().map(|span| span.name).collect();
        let fields: HashSet<_> = FIELDS.iter().map(|field| field.name).collect();
        let metrics: HashSet<_> = METRICS.iter().map(|metric| metric.name).collect();

        assert_eq!(spans.len(), SPANS.len());
        assert_eq!(fields.len(), FIELDS.len());
        assert_eq!(metrics.len(), METRICS.len());
    }

    #[test]
    fn every_entry_is_described() {
        let spans = SPANS.iter().map(|span| (span.name, span.description));
        let fields = FIELDS.iter().map(|field| (field.name, field.description));
        let metrics = METRICS.iter().map(|metric| (metric.name, metric.description));

        for (name, description) in spans.chain(fields).chain(metrics) {
            assert!(!description.is_empty(), "{name}");
        }
    }
}
