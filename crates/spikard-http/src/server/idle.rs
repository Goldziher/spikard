//! The time that a stream may stay silent: `ServerConfig::stream_idle_timeout_ms`.
//!
//! Step 4 knows the limit of the route. It wraps the body of every response in an [`IdleBody`], which counts the frames.
//! That is not enough for server-sent events, whose keep-alive comments are frames too, nor for a WebSocket connection,
//! which has no body. These leave an [`IdleLimit`] in the extensions of their response, step 4 fills it, and they
//! measure the silence themselves.
//!
//! None of these is polled while the client takes no data. An HTTP/1 socket has a [`WriteStall`] for that, and step 4
//! gives it the limit of the route through the [`WriteLimit`] in the extensions of the request. The requests of an HTTP/2
//! connection share the socket, so its [`WriteStall`] keeps the limit of the server, and `response_progress.rs` applies
//! the [`WriteLimit`] of each request.

use axum::body::{Body, Bytes, HttpBody};
use axum::response::Response;
use futures::{Stream, StreamExt};
use http_body::{Frame, SizeHint};
use std::future::Future;
use std::io;
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::time::{Instant, Sleep, sleep, timeout_at};

/// Apply `limit` to the body of a response, and to the stream that left an [`IdleLimit`] in its extensions.
pub(crate) fn enforce(response: Response, limit: Duration) -> Response {
    if let Some(idle) = response.extensions().get::<IdleLimit>() {
        // ~keep A response passes step 4 once, so nothing has set the limit before.
        let _ = idle.0.set(limit);
    }
    if response.body().is_end_stream() {
        return response;
    }
    response.map(|body| {
        Body::new(IdleBody {
            body,
            limit,
            silence: None,
        })
    })
}

/// The limit of a stream that measures its own silence. Clones share it. There is no limit until step 4 sets one.
#[derive(Debug, Clone, Default)]
pub(crate) struct IdleLimit(Arc<OnceLock<Duration>>);

impl IdleLimit {
    /// Run `task` until it ends. Drop it and return `None` when `activity` records nothing for longer than the limit.
    pub(crate) async fn watch<T>(&self, activity: &Activity, task: impl Future<Output = T>) -> Option<T> {
        let mut task = pin!(task);
        while let Some(deadline) = self.deadline(activity) {
            if let Ok(output) = timeout_at(deadline, task.as_mut()).await {
                return Some(output);
            }
            if self
                .deadline(activity)
                .is_some_and(|deadline| deadline <= Instant::now())
            {
                tracing::debug!("closing a stream that was silent for too long");
                return None;
            }
        }
        Some(task.await)
    }

    /// `None` when there is no limit, or one that ends after the last instant of the clock.
    fn deadline(&self, activity: &Activity) -> Option<Instant> {
        activity.last().checked_add(*self.0.get()?)
    }
}

/// The time of the last event or data frame, at first the time of creation.
#[derive(Debug)]
pub(crate) struct Activity(Mutex<Instant>);

impl Activity {
    /// An event or a data frame was sent or received.
    pub(crate) fn record(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn last(&self) -> Instant {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for Activity {
    fn default() -> Self {
        Self(Mutex::new(Instant::now()))
    }
}

/// End `stream` when it yields nothing for longer than `limit`.
pub(crate) fn end_when_silent<S>(stream: S, limit: IdleLimit) -> impl Stream<Item = S::Item> + Send + 'static
where
    S: Stream + Send + Unpin + 'static,
    S::Item: Send,
{
    futures::stream::unfold((stream, limit), |(mut stream, limit)| async move {
        let item = limit.watch(&Activity::default(), stream.next()).await.flatten()?;
        Some((item, (stream, limit)))
    })
    .fuse()
}

/// How long a write to the client may wait. `None` is no limit. Clones share it.
#[derive(Debug, Clone)]
pub(crate) struct WriteLimit(Arc<Mutex<Option<Duration>>>);

impl WriteLimit {
    pub(crate) fn new(limit: Option<Duration>) -> Self {
        Self(Arc::new(Mutex::new(limit)))
    }

    /// Replace the limit. A write that already waits keeps the one that it began with.
    pub(crate) fn set(&self, limit: Option<Duration>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = limit;
    }

    pub(crate) fn get(&self) -> Option<Duration> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Ends a connection whose client takes no data. A client that reads slowly but steadily stays connected.
#[derive(Debug)]
pub(crate) struct WriteStall {
    pub(crate) limit: WriteLimit,
    /// Runs while a write waits
    waiting: Option<Pin<Box<Sleep>>>,
}

impl WriteStall {
    pub(crate) const fn new(limit: WriteLimit) -> Self {
        Self { limit, waiting: None }
    }

    /// Pass on the result of a write, or fail when the writes have waited for longer than the limit.
    pub(crate) fn check<T>(&mut self, context: &mut Context<'_>, written: Poll<io::Result<T>>) -> Poll<io::Result<T>> {
        if written.is_ready() {
            self.waiting = None;
            return written;
        }
        if self.waiting.is_none() {
            self.waiting = self.limit.get().map(|limit| Box::pin(sleep(limit)));
        }
        let Some(waiting) = &mut self.waiting else {
            return Poll::Pending;
        };
        ready!(waiting.as_mut().poll(context));
        Poll::Ready(Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the client took no data for too long",
        )))
    }
}

/// A body that fails when it has no frame for longer than `limit`.
///
/// Only the wait for the body counts. A client that reads slowly does not make the body silent, and [`WriteStall`] ends
/// one that has stopped.
struct IdleBody {
    body: Body,
    limit: Duration,
    /// Runs while the body has no frame
    silence: Option<Pin<Box<Sleep>>>,
}

/// The client must not take the part of the body that it has for the whole, so the body ends with an error.
#[derive(Debug, thiserror::Error)]
#[error("the response stream was silent for {0:?}")]
pub(super) struct SilentStream(Duration);

/// The silence that a body failed for, also when later steps wrapped the error.
#[cfg(feature = "unstable-grpc")]
pub(super) fn silence_in<'error>(error: &'error (dyn std::error::Error + 'static)) -> Option<&'error SilentStream> {
    std::iter::successors(Some(error), |error| error.source()).find_map(|error| error.downcast_ref())
}

impl HttpBody for IdleBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        if let Poll::Ready(frame) = Pin::new(&mut this.body).poll_frame(context) {
            this.silence = None;
            return Poll::Ready(frame);
        }

        let limit = this.limit;
        let silence = this.silence.get_or_insert_with(|| Box::pin(sleep(limit)));
        ready!(silence.as_mut().poll(context));
        let error = SilentStream(limit);
        tracing::warn!(%error, "closing the connection");
        Poll::Ready(Some(Err(axum::Error::new(error))))
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, poll_fn};
    use tokio::time::timeout;

    const LIMIT: Duration = Duration::from_secs(10);

    fn limited() -> IdleLimit {
        let limit = IdleLimit::default();
        limit.0.set(LIMIT).expect("a new limit");
        limit
    }

    #[tokio::test(start_paused = true)]
    async fn a_task_without_activity_ends_at_the_limit() {
        let start = Instant::now();

        let output = limited().watch(&Activity::default(), pending::<()>()).await;

        assert_eq!(output, None);
        assert_eq!(start.elapsed().as_secs(), 10);
    }

    #[tokio::test(start_paused = true)]
    async fn activity_starts_the_time_again() {
        let start = Instant::now();
        let activity = Activity::default();

        let output = limited()
            .watch(&activity, async {
                sleep(Duration::from_secs(7)).await;
                activity.record();
                pending::<()>().await;
            })
            .await;

        assert_eq!(output, None);
        assert_eq!(start.elapsed().as_secs(), 17);
    }

    #[tokio::test(start_paused = true)]
    async fn a_task_has_no_limit_until_one_is_set() {
        let hour = async { sleep(Duration::from_secs(3600)).await };

        assert_eq!(IdleLimit::default().watch(&Activity::default(), hour).await, Some(()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_limit_past_the_end_of_the_clock_is_no_limit() {
        let limit = IdleLimit::default();
        limit.0.set(Duration::MAX).expect("a new limit");

        assert_eq!(limit.watch(&Activity::default(), async { 1 }).await, Some(1));
    }

    async fn waiting_write(stall: &mut WriteStall) -> io::Result<()> {
        poll_fn(|context| stall.check(context, Poll::Pending)).await
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_fails_when_no_data_leaves_until_the_limit() {
        let start = Instant::now();
        let mut stall = WriteStall::new(WriteLimit::new(Some(LIMIT)));

        timeout(Duration::from_secs(7), waiting_write(&mut stall))
            .await
            .expect_err("the write waits");
        poll_fn(|context| stall.check(context, Poll::Ready(Ok(()))))
            .await
            .expect("some data left");
        let error = waiting_write(&mut stall).await.expect_err("the client has stopped");

        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(start.elapsed().as_secs(), 17);
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_waits_for_the_limit_that_was_set_last() {
        let limit = WriteLimit::new(Some(LIMIT));
        limit.set(None);

        timeout(Duration::from_secs(3600), waiting_write(&mut WriteStall::new(limit)))
            .await
            .expect_err("there is no limit");
    }

    #[test]
    fn a_body_keeps_its_length() {
        let response = enforce(Response::new(Body::from("four")), LIMIT);

        assert_eq!(response.body().size_hint().exact(), Some(4));
        assert!(!response.body().is_end_stream());
    }
}
