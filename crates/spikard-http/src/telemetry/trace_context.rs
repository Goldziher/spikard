//! The trace context of a request, from its headers.

use axum::http::HeaderMap;
use spikard_core::TraceContext;

/// The trace that a request belongs to. Step 2 calls it once for each request.
///
/// Every request starts a trace of its own: `traceparent` and `tracestate` are not read yet.
pub(crate) fn extract(_headers: &HeaderMap) -> TraceContext {
    TraceContext::new_root()
}
