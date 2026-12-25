//! Step 5: the size of the request body.

use super::LayerState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Answer 413 to a `Content-Length` over `policy.body_limit`, and limit the body stream of every other request.
///
/// Records [`Step::BodyLimit`](super::Step::BodyLimit). Reads and buffers nothing: whoever reads the body gets the
/// error of `http_body_util::Limited`. Turns off the 2 MiB default of axum, so that `None` means no limit.
pub(crate) async fn enforce(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 5: body limit")
}
