//! Step 9: compressed request bodies and compressed responses.
//!
//! The settings of a compression layer are fixed, so `stack.rs` applies this step to each endpoint and not to the
//! router.

use super::StepProbe;
use crate::CompressionConfig;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{And, NotForContentType, SizeAbove};

/// Compresses a response from the minimum size on, but no gRPC message, image or event stream.
pub(crate) type CompressionPredicate =
    And<And<And<SizeAbove, NotForContentType>, NotForContentType>, NotForContentType>;

/// What [`decompress`] needs to know about its endpoint.
#[derive(Debug, Clone)]
pub(crate) struct DecompressionState {
    /// Largest body after decompression, from `RoutePolicy::body_limit`
    pub(crate) limit: Option<usize>,
    pub(crate) probe: StepProbe,
}

/// Decompress a gzip or brotli request body.
///
/// Records [`Step::Compression`](super::Step::Compression). It limits the decompressed bytes, so that a small body
/// cannot expand without bound, and removes `Content-Encoding` and `Content-Length`. Any other encoding gets 415.
pub(crate) async fn decompress(State(state): State<DecompressionState>, request: Request, next: Next) -> Response {
    let _ = (state, request, next);
    todo!("step 9: request decompression")
}

/// The layer that compresses the responses of an endpoint with `RoutePolicy::compression`.
pub(crate) fn response_layer(config: &CompressionConfig) -> CompressionLayer<CompressionPredicate> {
    let _ = config;
    todo!("step 9: response compression")
}
