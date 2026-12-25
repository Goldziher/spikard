//! Step 10: reading the request body.

use super::pipeline::RouteRuntime;
use crate::RequestData;
use crate::error::Error;
use axum::body::Body;

/// Read the body once and parse it as its declared content type says.
///
/// Records [`Step::BodyRead`](super::layers::Step::BodyRead). JSON, url-encoded and multipart bodies are parsed only
/// when the `Content-Type` header names them; the content is never inspected to guess its type. The limits of
/// `runtime.multipart` apply to a multipart body. A JSON body is parsed here only when the route has a request
/// schema or the capabilities of the handler ask for it.
///
/// # Errors
///
/// Returns [`Error::MalformedBody`], [`Error::ContentLengthMismatch`], [`Error::PayloadTooLarge`],
/// [`Error::UnsupportedMediaType`] or [`Error::Rejected`].
pub(crate) async fn read(runtime: &RouteRuntime, request: RequestData, body: Body) -> Result<RequestData, Error> {
    let _ = (runtime, request, body);
    todo!("step 10: body read")
}
