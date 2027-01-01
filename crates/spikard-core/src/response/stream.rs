use crate::sse_event::SseEvent;
use bytes::Bytes;
use futures_core::Stream;
use std::error::Error;
use std::fmt;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};
use tokio::sync::{mpsc, oneshot};

type BoxedStream<T> = Pin<Box<dyn Stream<Item = Result<T, StreamError>> + Send>>;

/// The reason why a producer ended a response body early
///
/// The status is already sent at that point, so the server closes the connection and logs the error.
#[derive(Debug, thiserror::Error)]
#[error("the response stream failed: {message}")]
#[non_exhaustive]
pub struct StreamError {
    message: String,
    #[source]
    source: Option<Box<dyn Error + Send + Sync>>,
}

impl StreamError {
    /// Create an error with a message for the log.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    /// Create an error from its cause.
    #[must_use]
    pub fn from_source(source: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        let source = source.into();
        Self {
            message: source.to_string(),
            source: Some(source),
        }
    }

    /// The message for the log
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// The client is gone, or the stream has ended
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the connection is closed")]
pub struct ConnectionClosed;

/// Why an item was not queued. Each variant returns the item.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TrySendError<T> {
    /// The buffer has no room
    #[error("the send buffer is full")]
    Full(T),
    /// The client is gone, or the stream has ended
    #[error("the connection is closed")]
    Closed(T),
    /// The item does not match the schema of the channel
    #[error("the item does not match the schema of the channel")]
    Rejected(T),
}

struct Sender<T> {
    items: mpsc::Sender<T>,
    failure: Arc<Mutex<Option<oneshot::Sender<StreamError>>>>,
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            failure: Arc::clone(&self.failure),
        }
    }
}

impl<T: Send> Sender<T> {
    async fn send(&self, item: T) -> Result<(), ConnectionClosed> {
        self.items.send(item).await.map_err(|_| ConnectionClosed)
    }

    fn try_send(&self, item: T) -> Result<(), TrySendError<T>> {
        self.items.try_send(item).map_err(|error| match error {
            mpsc::error::TrySendError::Full(item) => TrySendError::Full(item),
            mpsc::error::TrySendError::Closed(item) => TrySendError::Closed(item),
        })
    }

    fn fail(&self, error: StreamError) {
        let failure = self.failure.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(failure) = failure {
            // Without a receiver the client is gone, and nobody is left to tell.
            let _ = failure.send(error);
        }
    }
}

struct Receiver<T> {
    items: mpsc::Receiver<T>,
    failure: Option<oneshot::Receiver<StreamError>>,
    error: Option<StreamError>,
}

impl<T> Stream for Receiver<T> {
    type Item = Result<T, StreamError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if let Some(failure) = &mut this.failure
            && let Poll::Ready(outcome) = Pin::new(failure).poll(cx)
        {
            this.failure = None;
            if let Ok(error) = outcome {
                // Refuse new items, so that the error follows the ones already queued.
                this.items.close();
                this.error = Some(error);
            }
        }

        if let Some(item) = ready!(this.items.poll_recv(cx)) {
            return Poll::Ready(Some(Ok(item)));
        }
        // The last sender may have failed after the poll above.
        let late = this.failure.take().and_then(|mut failure| failure.try_recv().ok());
        Poll::Ready(this.error.take().or(late).map(Err))
    }
}

fn channel<T: Send + 'static>(capacity: NonZeroUsize) -> (Sender<T>, BoxedStream<T>) {
    let (sender, items) = mpsc::channel(capacity.get());
    let (failure_sender, failure) = oneshot::channel();
    let sender = Sender {
        items: sender,
        failure: Arc::new(Mutex::new(Some(failure_sender))),
    };
    let receiver = Receiver {
        items,
        failure: Some(failure),
        error: None,
    };
    (sender, Box::pin(receiver))
}

macro_rules! stream_types {
    ($(#[$stream_doc:meta])* $stream:ident, $(#[$sender_doc:meta])* $sender:ident, $item:ty) => {
        $(#[$stream_doc])*
        #[non_exhaustive]
        pub struct $stream(BoxedStream<$item>);

        impl $stream {
            /// Create a stream and the sender that feeds it
            ///
            /// The buffer holds `capacity` items. The stream ends when every clone of the sender is dropped.
            #[must_use]
            pub fn channel(capacity: NonZeroUsize) -> ($sender, Self) {
                let (sender, stream) = channel(capacity);
                ($sender(sender), Self(stream))
            }

            #[doc(hidden)]
            #[must_use]
            pub fn from_boxed(stream: BoxedStream<$item>) -> Self {
                Self(stream)
            }

            #[doc(hidden)]
            #[must_use]
            pub fn into_boxed(self) -> BoxedStream<$item> {
                self.0
            }

            #[doc(hidden)]
            pub fn boxed_mut(&mut self) -> &mut BoxedStream<$item> {
                &mut self.0
            }
        }

        impl fmt::Debug for $stream {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($stream)).finish_non_exhaustive()
            }
        }

        $(#[$sender_doc])*
        #[derive(Clone)]
        #[non_exhaustive]
        pub struct $sender(Sender<$item>);

        impl $sender {
            /// Queue an item, waiting while the buffer is full.
            ///
            /// # Errors
            ///
            /// Returns [`ConnectionClosed`] when the client is gone or the stream has ended.
            pub async fn send(&self, item: $item) -> Result<(), ConnectionClosed> {
                self.0.send(item).await
            }

            /// Queue an item if the buffer has room.
            ///
            /// # Errors
            ///
            /// Returns the item when the buffer is full, or when the client is gone or the stream has ended.
            pub fn try_send(&self, item: $item) -> Result<(), TrySendError<$item>> {
                self.0.try_send(item)
            }

            /// End the stream with an error, after the items already queued.
            ///
            /// It ends the stream for every clone of the sender. Only the first error counts.
            pub fn fail(&self, error: StreamError) {
                self.0.fail(error);
            }

            /// Wait until the client is gone or the stream has ended.
            pub async fn closed(&self) {
                self.0.items.closed().await;
            }
        }

        impl fmt::Debug for $sender {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($sender))
                    .field("closed", &self.0.items.is_closed())
                    .finish_non_exhaustive()
            }
        }
    };
}

stream_types!(
    /// A response body of byte chunks that are sent as they arrive
    ByteStream,
    /// The producing end of a [`ByteStream`]
    ByteSender,
    Bytes
);
stream_types!(
    /// A response body of Server-Sent Events that are sent as they arrive
    EventStream,
    /// The producing end of an [`EventStream`]
    EventSender,
    SseEvent
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::future::poll_fn;

    const TWO: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);

    async fn next<T>(stream: &mut BoxedStream<T>) -> Option<Result<T, String>> {
        let item = poll_fn(|cx| stream.as_mut().poll_next(cx)).await;
        item.map(|item| item.map_err(|error| error.message().to_string()))
    }

    fn bytes(text: &'static str) -> Bytes {
        Bytes::from_static(text.as_bytes())
    }

    #[tokio::test]
    async fn a_chunk_arrives_before_the_producer_finishes() {
        let (sender, stream) = ByteStream::channel(TWO);
        let mut stream = stream.into_boxed();

        sender.send(bytes("first")).await.unwrap();
        assert_eq!(next(&mut stream).await, Some(Ok(bytes("first"))));

        let second = sender.clone();
        drop(sender);
        second.send(bytes("second")).await.unwrap();
        drop(second);
        assert_eq!(next(&mut stream).await, Some(Ok(bytes("second"))));
        assert_eq!(next(&mut stream).await, None);
        assert_eq!(next(&mut stream).await, None);
    }

    #[tokio::test]
    async fn a_full_buffer_holds_the_sender_back() {
        let (sender, stream) = ByteStream::channel(NonZeroUsize::MIN);
        let mut stream = stream.into_boxed();
        sender.try_send(bytes("a")).unwrap();
        assert_eq!(sender.try_send(bytes("b")), Err(TrySendError::Full(bytes("b"))));

        let waiting = tokio::spawn(async move { sender.send(bytes("b")).await });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        assert_eq!(next(&mut stream).await, Some(Ok(bytes("a"))));
        assert_eq!(next(&mut stream).await, Some(Ok(bytes("b"))));
        assert_eq!(waiting.await.unwrap(), Ok(()));
    }

    #[tokio::test]
    async fn an_error_follows_the_queued_items_and_ends_the_stream() {
        let (sender, stream) = ByteStream::channel(TWO);
        let mut stream = stream.into_boxed();
        sender.try_send(bytes("a")).unwrap();
        sender.fail(StreamError::new("disk full"));
        sender.fail(StreamError::new("ignored"));

        assert_eq!(next(&mut stream).await, Some(Ok(bytes("a"))));
        assert_eq!(sender.send(bytes("b")).await, Err(ConnectionClosed));
        assert_eq!(sender.try_send(bytes("b")), Err(TrySendError::Closed(bytes("b"))));
        assert_eq!(next(&mut stream).await, Some(Err("disk full".to_string())));
        assert_eq!(next(&mut stream).await, None);
    }

    #[tokio::test]
    async fn an_error_reaches_a_reader_that_waits() {
        let (sender, stream) = ByteStream::channel(NonZeroUsize::MIN);
        let mut stream = stream.into_boxed();
        let reader = tokio::spawn(async move { next(&mut stream).await });
        tokio::task::yield_now().await;

        // The sender stays alive, so only the error can wake the reader.
        sender.fail(StreamError::new("late"));

        assert_eq!(reader.await.unwrap(), Some(Err("late".to_string())));
    }

    #[tokio::test]
    async fn an_error_of_a_dropped_sender_is_not_lost() {
        let (sender, stream) = ByteStream::channel(NonZeroUsize::MIN);
        sender.fail(StreamError::new("gone"));
        drop(sender);

        let mut stream = stream.into_boxed();
        assert_eq!(next(&mut stream).await, Some(Err("gone".to_string())));
        assert_eq!(next(&mut stream).await, None);
    }

    #[tokio::test]
    async fn dropping_the_stream_closes_the_sender() {
        let (sender, stream) = EventStream::channel(NonZeroUsize::MIN);
        let event = SseEvent::new(json!(1));
        drop(stream);

        sender.closed().await;
        assert_eq!(sender.send(event.clone()).await, Err(ConnectionClosed));
        assert_eq!(sender.try_send(event.clone()), Err(TrySendError::Closed(event)));
        // Nobody is left to receive it.
        sender.fail(StreamError::new("unseen"));
    }

    #[tokio::test]
    async fn events_arrive_in_order() {
        let (sender, stream) = EventStream::channel(TWO);
        let mut stream = stream.into_boxed();
        for number in [1, 2] {
            sender.send(SseEvent::new(json!(number))).await.unwrap();
        }
        drop(sender);

        assert_eq!(next(&mut stream).await, Some(Ok(SseEvent::new(json!(1)))));
        assert_eq!(next(&mut stream).await, Some(Ok(SseEvent::new(json!(2)))));
        assert_eq!(next(&mut stream).await, None);
    }

    #[test]
    fn an_error_keeps_its_cause() {
        let error = StreamError::from_source(std::io::Error::other("reset"));

        assert_eq!(error.to_string(), "the response stream failed: reset");
        assert_eq!(error.source().map(ToString::to_string), Some("reset".to_string()));
        assert!(StreamError::new("x").source().is_none());
    }
}
