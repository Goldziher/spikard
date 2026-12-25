//! The metrics of the server, through the `metrics` facade.
//!
//! No metric is recorded yet: the types here fix who calls what. [`names`](super::names) has the metrics.

use crate::server::route_table::RouteTable;
use axum::extract::Request;
use axum::http::{Extensions, Method, StatusCode};
use axum::response::Response;
use std::time::Duration;

/// The metrics of one application. [`Telemetry`](super::Telemetry) has it, and so do the extensions of a request.
///
/// The handles are resolved when the router is built, so an application installs its recorder before that.
#[derive(Debug)]
pub(crate) struct HttpMetrics;

impl HttpMetrics {
    /// `routes` bounds the values of the route label.
    pub(crate) const fn new(_routes: &RouteTable) -> Self {
        Self
    }

    /// Count a request as active until the guard is dropped, also when the client goes away or a later step panics.
    pub(crate) const fn active_request(&self, _method: &Method) -> ActiveRequest {
        ActiveRequest
    }

    /// The metrics of one request. `route` is the template of the matched route.
    pub(crate) const fn request(&self, _method: &Method, _route: Option<&str>) -> RequestMetrics {
        RequestMetrics
    }

    /// Count a request or a JSON-RPC call that the rate limit refuses. `extensions` are those of the request.
    #[allow(dead_code, reason = "step 6 does not count its refusals yet")]
    pub(crate) const fn rate_limited(_extensions: &Extensions) {}
}

/// Counts one request as active for as long as it lives.
#[derive(Debug)]
pub(crate) struct ActiveRequest;

/// The metrics of one request, with its labels. Clones describe the same request.
#[derive(Debug, Clone)]
pub(crate) struct RequestMetrics;

impl RequestMetrics {
    /// Count the bytes of the request body as the later steps read them.
    pub(crate) const fn measure_request(&self, request: Request) -> Request {
        request
    }

    /// Record the head of the response.
    pub(crate) const fn finish(&self, _status: StatusCode, _duration: Duration) {}

    /// Record the size of the response body when the body ends or is dropped.
    pub(crate) const fn measure_response(&self, response: Response) -> Response {
        response
    }
}

/// What kind of stream an [`ActiveStream`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code, reason = "no stream opens an `ActiveStream` yet")]
pub(crate) enum StreamKind {
    /// Server-sent events
    Sse,
    /// A WebSocket connection
    WebSocket,
    /// Any other response body without a known length
    Body,
}

/// Counts one stream as open for as long as it lives. The task of the stream owns it.
#[derive(Debug)]
#[allow(dead_code, reason = "no stream opens an `ActiveStream` yet")]
pub(crate) struct ActiveStream;

impl ActiveStream {
    /// `extensions` are those of the request that opened the stream, and `route` is the template of its route.
    #[allow(dead_code, reason = "no stream opens an `ActiveStream` yet")]
    pub(crate) const fn open(_extensions: &Extensions, _route: &str, _kind: StreamKind) -> Self {
        Self
    }
}
