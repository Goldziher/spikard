//! The end of a gRPC response whose body fails.

use super::idle::silence_in;
use crate::error::Error;
use crate::grpc::service::grpc_status_trailers;
use axum::body::{Body, Bytes, HttpBody};
use http_body::{Frame, SizeHint};
use std::convert::Infallible;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::task::{Context, Poll};
use tonic::{Code, Status};

/// Ends with a status in the trailers when `body` fails or panics.
///
/// Without a status, the client sees a transport error and not the outcome of its call.
pub(super) struct StatusBody {
    /// `None` after a failure
    body: Option<Body>,
}

impl StatusBody {
    pub(super) const fn new(body: Body) -> Self {
        Self { body: Some(body) }
    }
}

impl HttpBody for StatusBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        let Some(body) = &mut this.body else {
            return Poll::Ready(None);
        };
        let polled = catch_unwind(AssertUnwindSafe(|| Pin::new(body).poll_frame(context)));
        let status = match polled {
            Ok(Poll::Pending) => return Poll::Pending,
            Ok(Poll::Ready(None)) => return Poll::Ready(None),
            Ok(Poll::Ready(Some(Ok(frame)))) => return Poll::Ready(Some(Ok(frame))),
            Ok(Poll::Ready(Some(Err(error)))) => status_of_body_error(error),
            Err(payload) => internal(&Error::from_panic(payload.as_ref())),
        };
        this.body = None;
        Poll::Ready(Some(Ok(Frame::trailers(grpc_status_trailers(&status)))))
    }

    fn is_end_stream(&self) -> bool {
        self.body.as_ref().is_none_or(HttpBody::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        self.body.as_ref().map(HttpBody::size_hint).unwrap_or_default()
    }
}

fn status_of_body_error(error: axum::Error) -> Status {
    // ~keep Step 4 logged the silence.
    if let Some(silence) = silence_in(&error) {
        return Status::deadline_exceeded(silence.to_string());
    }
    internal(&Error::internal(error))
}

/// Log a failure of the server. The status has none of its text.
fn internal(error: &Error) -> Status {
    error.log_failure();
    let problem = error.to_problem();
    Status::new(Code::Internal, problem.detail.unwrap_or(problem.title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderMap;
    use futures::stream;
    use http_body_util::BodyExt;
    use std::io;

    async fn collect(body: Body) -> (Bytes, HeaderMap) {
        let collected = StatusBody::new(body)
            .collect()
            .await
            .expect("a status in place of an error");
        let trailers = collected.trailers().cloned().expect("trailers");
        (collected.to_bytes(), trailers)
    }

    #[tokio::test]
    async fn a_failure_after_some_data_is_an_internal_error_without_its_text() {
        let fails = Body::from_stream(stream::iter([
            Ok(Bytes::from_static(b"data")),
            Err(io::Error::other("secret-marker")),
        ]));
        let mut polls = 0;
        let panics = Body::from_stream(stream::poll_fn(move |_| -> Poll<Option<Result<Bytes, Infallible>>> {
            polls += 1;
            assert!(polls == 1, "secret-marker");
            Poll::Ready(Some(Ok(Bytes::from_static(b"data"))))
        }));

        for body in [fails, panics] {
            let (data, trailers) = collect(body).await;

            assert_eq!(data, "data");
            assert_eq!(trailers["grpc-status"], "13");
            assert!(!format!("{trailers:?}").contains("secret-marker"), "{trailers:?}");
        }
    }

    #[tokio::test]
    async fn a_body_that_does_not_fail_is_unchanged() {
        let body = StatusBody::new(Body::from("data"));
        assert_eq!(body.size_hint().exact(), Some(4));

        let collected = body.collect().await.expect("no failure");

        assert!(collected.trailers().is_none());
        assert_eq!(collected.to_bytes(), "data");
    }
}
