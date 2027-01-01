//! The sending side of a WebSocket connection.

use super::message::{CloseFrame, WebSocketPayload, WebSocketSendError};
use crate::asyncapi::ChannelSchemas;
use crate::connection::ConnectionId;
use crate::error::loggable_failures;
use serde::Serialize;
use serde_json::Value;
use spikard_core::{ConnectionClosed, TrySendError};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;
use tracing::error;

/// What waits for the task that writes to the socket.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outbound {
    Message(WebSocketPayload),
    /// Always the last item
    Close(CloseFrame),
}

/// Sends messages to the client of one connection.
///
/// Clones send on the same connection, and any task can hold one. `WebSocketConfig::send_buffer` messages wait in memory
/// when the client is slow.
#[derive(Clone)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct WebSocketSender {
    id: ConnectionId,
    queue: mpsc::Sender<Outbound>,
    closing: Arc<AtomicBool>,
    schemas: Option<ChannelSchemas>,
}

impl WebSocketSender {
    /// A sender with room for `capacity` messages, and the queue that the writer of the connection empties.
    ///
    /// The connection is closed for every clone when the receiver is dropped.
    pub(super) fn channel(
        id: ConnectionId,
        capacity: usize,
        schemas: Option<ChannelSchemas>,
    ) -> (Self, mpsc::Receiver<Outbound>) {
        let (queue, outbound) = mpsc::channel(capacity);
        let sender = Self {
            id,
            queue,
            closing: Arc::default(),
            schemas,
        };
        (sender, outbound)
    }

    /// Queue a message, waiting while the buffer is full.
    ///
    /// # Errors
    ///
    /// Returns [`WebSocketSendError::Closed`] when the connection is closed. On a route with a schema for outbound
    /// messages it returns [`WebSocketSendError::Encode`] for a message that is not JSON and
    /// [`WebSocketSendError::Schema`] for one that does not match, and sends nothing.
    pub async fn send(&self, message: WebSocketPayload) -> Result<(), WebSocketSendError> {
        self.check(&message)?;
        Ok(self.queue_message(message).await?)
    }

    /// Queue a message if the buffer has room.
    ///
    /// # Errors
    ///
    /// Returns the message when the buffer is full, when the connection is closed, or when the message does not match
    /// the schema of the route. The log says why a message does not match.
    pub fn try_send(&self, message: WebSocketPayload) -> Result<(), TrySendError<WebSocketPayload>> {
        if self.check(&message).is_err() {
            return Err(TrySendError::Rejected(message));
        }
        if self.is_closed() {
            return Err(TrySendError::Closed(message));
        }
        match self.queue.try_reserve() {
            Ok(permit) => {
                permit.send(Outbound::Message(message));
                Ok(())
            }
            Err(mpsc::error::TrySendError::Full(())) => Err(TrySendError::Full(message)),
            Err(mpsc::error::TrySendError::Closed(())) => Err(TrySendError::Closed(message)),
        }
    }

    /// Queue a value as a JSON text message, waiting while the buffer is full.
    ///
    /// # Errors
    ///
    /// Returns [`WebSocketSendError::Encode`] when the value cannot be JSON, and the errors of [`send`](Self::send).
    #[allow(clippy::future_not_send, reason = "a `Sync` bound would narrow the public signature")]
    pub async fn send_json<T: Serialize + ?Sized>(&self, value: &T) -> Result<(), WebSocketSendError> {
        let text = serde_json::to_string(value).map_err(WebSocketSendError::Encode)?;
        self.send(WebSocketPayload::Text(text)).await
    }

    /// Close the connection after the messages that are already queued. Every later send fails.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectionClosed`] when the connection is closed, or when another call closes it.
    pub async fn close(&self, frame: CloseFrame) -> Result<(), ConnectionClosed> {
        let room = self.queue.reserve().await.map_err(|_| ConnectionClosed)?;
        if self.closing.swap(true, Ordering::AcqRel) {
            return Err(ConnectionClosed);
        }
        room.send(Outbound::Close(frame));
        Ok(())
    }

    /// Whether the connection takes no more messages
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closing.load(Ordering::Acquire) || self.queue.is_closed()
    }

    /// Whether a caller of [`close`](Self::close), or the server, ended the connection. A client that is gone does not
    /// make this true.
    pub(super) fn closed_on_purpose(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    /// Take no more messages. Returns `false` when the connection was already closed.
    pub(super) fn shut(&self) -> bool {
        !self.closing.swap(true, Ordering::AcqRel) && !self.queue.is_closed()
    }

    /// Queue a message without a check against the schemas.
    pub(super) async fn queue_message(&self, message: WebSocketPayload) -> Result<(), ConnectionClosed> {
        let room = self.queue.reserve().await.map_err(|_| ConnectionClosed)?;
        // Another task may have closed the connection during the wait. ~keep
        if self.closing.load(Ordering::Acquire) {
            return Err(ConnectionClosed);
        }
        room.send(Outbound::Message(message));
        Ok(())
    }

    /// Check a message against the outbound schemas. A failure is logged without the message.
    fn check(&self, message: &WebSocketPayload) -> Result<(), WebSocketSendError> {
        let Some(schemas) = self.schemas.as_ref().filter(|schemas| schemas.has_outbound()) else {
            return Ok(());
        };
        let value: Value = serde_json::from_slice(message.as_bytes()).map_err(|error| {
            error!(
                websocket.connection.id = %self.id,
                json.error.line = error.line(),
                json.error.column = error.column(),
                "a message is not JSON and was not sent"
            );
            WebSocketSendError::Encode(error)
        })?;
        schemas.check_outbound(None, &value).map_err(|failures| {
            error!(
                websocket.connection.id = %self.id,
                count = failures.len(),
                failures = ?loggable_failures(&failures),
                "a message does not match the schemas of its channel and was not sent"
            );
            WebSocketSendError::Schema(failures)
        })
    }
}

impl fmt::Debug for WebSocketSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSocketSender")
            .field("closed", &self.is_closed())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(text: &str) -> WebSocketPayload {
        WebSocketPayload::Text(text.to_string())
    }

    fn normal() -> CloseFrame {
        CloseFrame::new(CloseFrame::NORMAL, "done").expect("valid frame")
    }

    #[tokio::test]
    async fn a_full_buffer_returns_the_message_and_holds_send_back() {
        let (sender, mut outbound) = WebSocketSender::channel(ConnectionId::next(), 1, None);
        sender.send(text("a")).await.expect("room for one");
        assert_eq!(sender.try_send(text("b")), Err(TrySendError::Full(text("b"))));

        let waiting = tokio::spawn({
            let sender = sender.clone();
            async move { sender.send(text("b")).await }
        });
        tokio::task::yield_now().await;
        assert!(!waiting.is_finished());

        assert_eq!(outbound.recv().await, Some(Outbound::Message(text("a"))));
        assert_eq!(outbound.recv().await, Some(Outbound::Message(text("b"))));
        assert!(waiting.await.expect("no panic").is_ok());
    }

    #[tokio::test]
    async fn a_close_follows_the_queued_messages_and_ends_every_clone() {
        let (sender, mut outbound) = WebSocketSender::channel(ConnectionId::next(), 4, None);
        let clone = sender.clone();
        sender.send(text("last")).await.expect("open");

        sender.close(normal()).await.expect("first close");

        assert!(clone.is_closed());
        assert!(matches!(
            clone.send(text("late")).await,
            Err(WebSocketSendError::Closed(ConnectionClosed))
        ));
        assert_eq!(clone.try_send(text("late")), Err(TrySendError::Closed(text("late"))));
        assert_eq!(clone.close(normal()).await, Err(ConnectionClosed));
        assert_eq!(outbound.recv().await, Some(Outbound::Message(text("last"))));
        assert_eq!(outbound.recv().await, Some(Outbound::Close(normal())));
        assert!(outbound.try_recv().is_err());
    }

    #[tokio::test]
    async fn only_the_first_end_of_a_connection_counts() {
        let (sender, mut outbound) = WebSocketSender::channel(ConnectionId::next(), 4, None);
        sender.send(text("queued")).await.expect("open");

        assert!(sender.shut());

        assert!(sender.is_closed());
        assert!(!sender.shut());
        assert_eq!(sender.close(normal()).await, Err(ConnectionClosed));
        assert_eq!(sender.try_send(text("late")), Err(TrySendError::Closed(text("late"))));
        assert_eq!(outbound.recv().await, Some(Outbound::Message(text("queued"))));
        assert!(outbound.try_recv().is_err());

        let (sender, _outbound) = WebSocketSender::channel(ConnectionId::next(), 4, None);
        sender.close(normal()).await.expect("first close");
        assert!(!sender.shut());
    }

    #[tokio::test]
    async fn a_dropped_queue_closes_the_connection() {
        let (sender, outbound) = WebSocketSender::channel(ConnectionId::next(), 1, None);

        drop(outbound);

        assert!(sender.is_closed());
        assert_eq!(sender.try_send(text("a")), Err(TrySendError::Closed(text("a"))));
        assert_eq!(sender.close(normal()).await, Err(ConnectionClosed));
        assert!(!sender.shut());
    }

    #[tokio::test]
    async fn a_message_that_does_not_match_the_schema_is_not_queued() {
        let schema = json!({"type": "object", "required": ["id"]});
        let schemas = ChannelSchemas::new(None, Some(&schema)).expect("valid schema");
        let (sender, mut outbound) = WebSocketSender::channel(ConnectionId::next(), 4, Some(schemas));

        assert!(matches!(
            sender.send_json(&json!({})).await,
            Err(WebSocketSendError::Schema(failures)) if failures.len() == 1
        ));
        assert!(matches!(
            sender.send(text("{")).await,
            Err(WebSocketSendError::Encode(_))
        ));
        assert_eq!(sender.try_send(text("{}")), Err(TrySendError::Rejected(text("{}"))));
        sender.send_json(&json!({"id": 1})).await.expect("valid message");

        assert_eq!(outbound.recv().await, Some(Outbound::Message(text(r#"{"id":1}"#))));
        assert!(outbound.try_recv().is_err());
    }
}
