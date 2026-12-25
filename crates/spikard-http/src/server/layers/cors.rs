//! Step 3: cross-origin requests.

use super::LayerState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Answer a preflight request, and add the CORS headers to every other response, rejections included.
///
/// Records [`Step::Cors`](super::Step::Cors). Without `policy.cors` it only calls `next`. The policy of a preflight
/// is the one of the method that it asks for, see
/// [`PolicyTable::for_request`](crate::server::policy::PolicyTable::for_request). A preflight ends here, so it needs
/// no credentials and takes no token of the rate limit.
pub(crate) async fn apply(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 3: CORS")
}
