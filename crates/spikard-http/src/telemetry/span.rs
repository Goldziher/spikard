//! The span of a request, which step 2 opens for every request.

use super::metrics::RequestMetrics;
use super::{Telemetry, method_name, names};
use crate::error::FailureInfo;
use axum::extract::{MatchedPath, Request};
use axum::response::Response;
use spikard_core::TraceContext;
use std::fmt;
use std::time::Instant;
use tracing::Span;
use tracing::field::{Empty, debug};

/// The span of a request with what its end needs. Clones describe the same request.
#[derive(Clone)]
pub(crate) struct RequestSpan {
    span: Span,
    started: Instant,
    pub(crate) metrics: RequestMetrics,
}

impl RequestSpan {
    /// Open the span as a child of the current one.
    ///
    /// The path is the only field that can hold data of the client, except for the headers that the configuration lists.
    pub(crate) fn open(telemetry: &Telemetry, request: &Request, id: Option<&str>, trace: &TraceContext) -> Self {
        let method = method_name(request.method());
        let route = request.extensions().get::<MatchedPath>().map(MatchedPath::as_str);
        let span = tracing::info_span!(
            target: names::REQUEST_TARGET,
            names::REQUEST_SPAN.name,
            { names::OTEL_NAME.name } = %Title { method, route },
            { names::OTEL_KIND.name } = "server",
            { names::HTTP_REQUEST_METHOD.name } = method,
            { names::HTTP_ROUTE.name } = route,
            { names::URL_PATH.name } = request.uri().path(),
            { names::HTTP_REQUEST_ID.name } = id,
            { names::TRACE_ID.name } = trace.trace_id(),
            { names::HTTP_REQUEST_HEADERS.name } = telemetry.recorded_headers.of(request.headers()).map(debug),
            { names::HTTP_RESPONSE_STATUS_CODE.name } = Empty,
            { names::REQUEST_DURATION_MS.name } = Empty,
            { names::ERROR_TYPE.name } = Empty,
            { names::PROBLEM_CODE.name } = Empty,
            { names::ERROR_DETAIL.name } = Empty,
            { names::EXCEPTION_TYPE.name } = Empty,
        );
        Self {
            span,
            started: Instant::now(),
            metrics: telemetry.metrics.request(request.method(), route),
        }
    }

    pub(crate) const fn span(&self) -> &Span {
        &self.span
    }

    /// Record the head of the response. Step 2 calls it, or step 1 for a panic that step 2 did not see.
    pub(crate) fn finish(&self, response: &Response) {
        let status = response.status();
        let duration = self.started.elapsed();
        self.span.record(names::HTTP_RESPONSE_STATUS_CODE.name, status.as_u16());
        self.span
            .record(names::REQUEST_DURATION_MS.name, duration.as_secs_f64() * 1000.0);
        let failure = response.extensions().get::<FailureInfo>();
        if let Some(FailureInfo(error)) = failure {
            error.record_on(&self.span);
        }
        if status.is_server_error() {
            let error_type = failure.map_or_else(|| status.as_str(), |FailureInfo(error)| error.error_type());
            self.span.record(names::ERROR_TYPE.name, error_type);
        }
        self.metrics.finish(status, duration);
    }
}

/// The name of the span for OpenTelemetry. It has the template and never the path, so that the names are few.
struct Title<'a> {
    method: &'a str,
    route: Option<&'a str>,
}

impl fmt::Display for Title<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.method)?;
        match self.route {
            Some(route) => write!(formatter, " {route}"),
            None => Ok(()),
        }
    }
}
