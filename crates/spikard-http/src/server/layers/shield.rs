//! Step 1: a panic becomes a 500 problem.

use super::LayerState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Answer a panic of any later step with [`Error::Panic`](crate::Error::Panic).
///
/// Records [`Step::PanicShield`](super::Step::PanicShield), inserts an empty [`RequestIdCell`](super::RequestIdCell)
/// and runs `next` inside `tower_http::catch_panic::CatchPanic`, whose responder holds a clone of the cell. The body
/// of the response has no text of the panic. The log has it, with the request ID.
pub(crate) async fn catch_panic(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 1: panic shield")
}
