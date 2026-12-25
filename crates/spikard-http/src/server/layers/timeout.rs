//! Step 4: the time until the response headers.

use super::LayerState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Answer 408 when the later steps do not return the response headers within `policy.timeout`.
///
/// Records [`Step::Timeout`](super::Step::Timeout). The time covers the arrival of the request body, and does not
/// cover the response body, so a stream is not cut off.
pub(crate) async fn enforce(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 4: timeout")
}
