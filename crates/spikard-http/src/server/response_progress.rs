//! Whether an HTTP/2 client takes the data of a response.
//!
//! A client can stop one stream of a connection and still use the others, so the socket shows nothing. hyper does not
//! poll the body while it waits for the client, so the body cannot measure the wait either. The task of the request
//! does: [`watch`] drops the request when nothing of its data was written for longer than its [`WriteLimit`], which
//! resets the stream.

use super::idle::WriteLimit;
use axum::Router as AxumRouter;
use axum::body::{Body, HttpBody};
use axum::http::{HeaderMap, Request, Response};
use bytes::{Buf, Bytes};
use http_body::{Frame, SizeHint};
use std::convert::Infallible;
use std::future::{Future, poll_fn};
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker, ready};
use std::time::Duration;
use tokio::time::{Instant, Sleep, sleep_until};
use tower::ServiceExt;

tokio::task_local! {
    /// The response of the request that the task runs. The executor of hyper cannot pass it to the request.
    static PROGRESS: Arc<Progress>;
}

/// Run a request until it ends, or until its client has taken no data for too long.
///
/// `limit` is the one of the server. Step 4 replaces it with the one of the route.
pub(super) async fn watch(limit: Option<Duration>, request: impl Future<Output = ()> + Send) {
    let progress = Arc::new(Progress::new(limit));
    let mut request = pin!(PROGRESS.scope(Arc::clone(&progress), request));
    let mut timer: Option<Pin<Box<Sleep>>> = None;
    poll_fn(|context| {
        if request.as_mut().poll(context).is_ready() {
            return Poll::Ready(());
        }
        // ~keep Only the poll above hands out data, so there is no need to wake for a new deadline.
        while let Some(deadline) = progress.deadline() {
            if deadline <= Instant::now() {
                tracing::debug!("resetting a stream whose client took no data for too long");
                return Poll::Ready(());
            }
            let timer = timer.get_or_insert_with(|| Box::pin(sleep_until(deadline)));
            if timer.is_elapsed() {
                timer.as_mut().reset(deadline);
            }
            ready!(timer.as_mut().poll(context));
        }
        Poll::Pending
    })
    .await;
}

/// Answer a request in the task that [`watch`] runs.
pub(super) async fn answer(
    router: AxumRouter,
    mut request: Request<Body>,
) -> Result<Response<TrackedBody>, Infallible> {
    let progress = PROGRESS
        .try_with(Arc::clone)
        .unwrap_or_else(|_| Arc::new(Progress::new(None)));
    request.extensions_mut().insert(progress.limit.clone());
    let response = router.oneshot(request).await?;
    Ok(response.map(|body| TrackedBody::new(body, progress)))
}

/// The data of one response that the client still has to take.
#[derive(Debug)]
struct Progress {
    limit: WriteLimit,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    /// The bytes that hyper has and did not write yet
    waiting: usize,
    /// When these bytes began to wait, or when some of them were written
    since: Instant,
    /// The task that waits until everything is written
    on_drained: Option<Waker>,
}

impl Progress {
    fn new(limit: Option<Duration>) -> Self {
        Self {
            limit: WriteLimit::new(limit),
            state: Mutex::new(State {
                waiting: 0,
                since: Instant::now(),
                on_drained: None,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// When the client has taken no data for too long. `None` when no data waits, or when there is no limit.
    fn deadline(&self) -> Option<Instant> {
        let since = self.state().waiting_since();
        since?.checked_add(self.limit.get()?)
    }

    /// Note that `bytes` were written or dropped.
    fn release(&self, bytes: usize) {
        let drained = self.state().release(bytes);
        if let Some(waker) = drained {
            waker.wake();
        }
    }
}

impl State {
    fn hand_out(&mut self, bytes: usize) {
        if self.waiting == 0 {
            self.since = Instant::now();
        }
        self.waiting += bytes;
    }

    /// Returns the task to wake when nothing waits any more.
    fn release(&mut self, bytes: usize) -> Option<Waker> {
        if bytes == 0 {
            return None;
        }
        self.waiting = self.waiting.saturating_sub(bytes);
        self.since = Instant::now();
        if self.waiting == 0 {
            self.on_drained.take()
        } else {
            None
        }
    }

    fn waiting_since(&self) -> Option<Instant> {
        (self.waiting > 0).then_some(self.since)
    }

    fn poll_drained(&mut self, context: &Context<'_>) -> Poll<()> {
        if self.waiting == 0 {
            return Poll::Ready(());
        }
        self.on_drained = Some(context.waker().clone());
        Poll::Pending
    }
}

/// The body of a response, which does not end before its data is written.
///
/// hyper forgets a request when its body ends, also when the client did not take the last chunk yet.
pub(super) struct TrackedBody {
    body: Body,
    progress: Arc<Progress>,
    /// `body` has no more frames
    ended: bool,
    /// The last frame, until the data before it is written
    trailers: Option<HeaderMap>,
}

impl TrackedBody {
    const fn new(body: Body, progress: Arc<Progress>) -> Self {
        Self {
            body,
            progress,
            ended: false,
            trailers: None,
        }
    }
}

impl HttpBody for TrackedBody {
    type Data = Chunk;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        if !this.ended {
            match ready!(Pin::new(&mut this.body).poll_frame(context)) {
                Some(Ok(frame)) => match frame.into_data() {
                    Ok(data) => {
                        let chunk = Chunk::new(data, Arc::clone(&this.progress));
                        return Poll::Ready(Some(Ok(Frame::data(chunk))));
                    }
                    Err(frame) => this.trailers = frame.into_trailers().ok(),
                },
                Some(Err(error)) => return Poll::Ready(Some(Err(error))),
                None => {}
            }
            this.ended = true;
        }
        let drained = this.progress.state().poll_drained(context);
        ready!(drained);
        Poll::Ready(this.trailers.take().map(|trailers| Ok(Frame::trailers(trailers))))
    }

    fn is_end_stream(&self) -> bool {
        self.trailers.is_none()
            && (self.ended || self.body.is_end_stream())
            && self.progress.state().waiting_since().is_none()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// Data of a response, which notes in its [`Progress`] how much of it was written.
#[derive(Debug)]
pub(super) struct Chunk {
    data: Bytes,
    progress: Arc<Progress>,
}

impl Chunk {
    fn new(data: Bytes, progress: Arc<Progress>) -> Self {
        progress.state().hand_out(data.len());
        Self { data, progress }
    }
}

impl Buf for Chunk {
    fn remaining(&self) -> usize {
        self.data.remaining()
    }

    fn chunk(&self) -> &[u8] {
        self.data.chunk()
    }

    fn advance(&mut self, count: usize) {
        self.data.advance(count);
        self.progress.release(count);
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        self.progress.release(self.data.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use futures::{FutureExt, stream};
    use http_body_util::{BodyExt, StreamBody};
    use std::future::pending;
    use tokio::time::sleep;

    const LIMIT: Duration = Duration::from_secs(10);

    /// Take the next data of `body`, like hyper does before it waits for the client.
    async fn next_chunk(body: &mut TrackedBody) -> Chunk {
        let frame = body.frame().await.expect("a frame").expect("no failure");
        frame.into_data().expect("data")
    }

    fn current_body(body: impl Into<Body>) -> TrackedBody {
        TrackedBody::new(body.into(), PROGRESS.with(Arc::clone))
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_ends_when_its_data_waits_for_longer_than_the_limit() {
        let start = Instant::now();

        watch(Some(LIMIT), async {
            let _waiting = next_chunk(&mut current_body("data")).await;
            pending::<()>().await;
        })
        .await;

        assert_eq!(start.elapsed().as_secs(), 10);
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_takes_some_data_gets_the_whole_limit_again() {
        let start = Instant::now();

        watch(Some(LIMIT), async {
            let mut waiting = next_chunk(&mut current_body("data")).await;
            sleep(Duration::from_secs(7)).await;
            waiting.advance(1);
            pending::<()>().await;
        })
        .await;

        assert_eq!(start.elapsed().as_secs(), 17);
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_whose_data_was_written_may_wait() {
        let start = Instant::now();

        watch(Some(LIMIT), async {
            drop(next_chunk(&mut current_body("data")).await);
            sleep(Duration::from_secs(3600)).await;
        })
        .await;

        assert_eq!(start.elapsed().as_secs(), 3600);
    }

    #[tokio::test(start_paused = true)]
    async fn the_limit_can_be_replaced_until_the_data_waits() {
        let start = Instant::now();

        watch(None, async {
            PROGRESS.with(|progress| progress.limit.set(Some(LIMIT)));
            let _waiting = next_chunk(&mut current_body("data")).await;
            pending::<()>().await;
        })
        .await;

        assert_eq!(start.elapsed().as_secs(), 10);
    }

    #[tokio::test]
    async fn a_body_ends_after_its_data_was_written() {
        let trailers = HeaderMap::from_iter([(axum::http::header::ETAG, HeaderValue::from_static("1"))]);
        let frames = [
            Ok::<_, Infallible>(Frame::data(Bytes::from_static(b"data"))),
            Ok(Frame::trailers(trailers.clone())),
        ];
        let with_trailers = Body::new(StreamBody::new(stream::iter(frames)));

        for (body, last) in [(Body::from("data"), None), (with_trailers, Some(trailers))] {
            let mut body = TrackedBody::new(body, Arc::new(Progress::new(None)));
            let chunk = next_chunk(&mut body).await;
            assert!(body.frame().now_or_never().is_none(), "the data waits");
            assert!(!body.is_end_stream());

            drop(chunk);

            let frame = body.frame().await.map(|frame| frame.expect("no failure"));
            assert_eq!(frame.and_then(|frame| frame.into_trailers().ok()), last);
            assert!(body.is_end_stream());
        }
    }

    #[test]
    fn a_response_without_a_body_ends_at_once() {
        assert!(TrackedBody::new(Body::empty(), Arc::new(Progress::new(None))).is_end_stream());
    }
}
