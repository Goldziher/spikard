//! Step 2: the request ID and the request span.

use super::LayerState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Accept or create the `x-request-id` of a request, and run the later steps in the span of the request.
///
/// Records [`Step::RequestId`](super::Step::RequestId). Keeps a valid ID of the client and replaces any other, with
/// the rules of `server/request_id.rs`. Leaves the ID in the request header, in
/// [`RequestIdCell`](super::RequestIdCell) and on the response. A policy with `request_id` off gets the span only,
/// and an ID that the client sent is not returned.
pub(crate) async fn identify(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 2: request ID and span")
}
