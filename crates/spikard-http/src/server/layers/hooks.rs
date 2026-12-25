//! Step 7: the `on_request` hooks, and the boundary that runs the `on_error` hooks.

use super::LayerState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Run the `on_request` hooks before the later steps, and the `on_error` hooks when one of them fails.
///
/// Records [`Step::OnRequest`](super::Step::OnRequest). It then:
///
/// 1. builds `RequestData` from the head of the request, without the body, and runs
///    [`run_request_hooks`](crate::lifecycle::run_request_hooks);
/// 2. writes the headers of the returned data back to the request, and puts the data in its extensions;
/// 3. calls `next`;
/// 4. runs [`run_error_hooks`](crate::lifecycle::run_error_hooks) for a response that carries `FailureInfo`, or whose
///    status is 5xx. A 404 or 405 without a route, and a 4xx that the handler returned, are not failures.
///
/// A hook that answers skips to the `on_response` hooks, which run here because step 13 does not. `on_error` runs for
/// its response only when the status is 5xx.
pub(crate) async fn run(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 7: on_request hooks and error boundary")
}
