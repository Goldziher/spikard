//! What the factory of a server-sent events route knows about a connection.

use crate::RequestData;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use std::fmt;

/// The header with the ID of the last event that a client got before it lost its connection.
const LAST_EVENT_ID: &str = "last-event-id";

/// A connection that a client asks for.
#[derive(Clone)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct SseContext {
    request: RequestData,
    connection_id: ConnectionId,
    cancellation: Cancellation,
}

impl SseContext {
    pub(super) fn new(handshake: &Handshake) -> Self {
        Self {
            request: handshake.request.clone(),
            connection_id: handshake.id,
            cancellation: handshake.cancellation.clone(),
        }
    }

    /// The request: its path parameters, query, headers, cookies and claims
    #[must_use]
    pub const fn request(&self) -> &RequestData {
        &self.request
    }

    /// The ID of the last event that the client got, when it connects again. `None` for a new client, and for an ID that
    /// is not UTF-8.
    #[must_use]
    pub fn last_event_id(&self) -> Option<&str> {
        let id = self.request.header(LAST_EVENT_ID)?;
        std::str::from_utf8(id.as_bytes()).ok().filter(|id| !id.is_empty())
    }

    /// The number of the connection
    #[must_use]
    pub const fn connection_id(&self) -> ConnectionId {
        self.connection_id
    }

    /// Fires when the connection is over. A task that the producer starts can wait for it.
    #[must_use]
    pub const fn cancellation(&self) -> &Cancellation {
        &self.cancellation
    }
}

/// Leaves the request out, because its headers can hold credentials.
impl fmt::Debug for SseContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SseContext")
            .field("connection_id", &self.connection_id)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{Extensions, HeaderName, HeaderValue, Method, Uri};
    use std::sync::Arc;

    fn context(last_event_id: Option<&'static [u8]>) -> SseContext {
        let mut request = RequestData::builder(Method::GET, Uri::from_static("/events"));
        if let Some(id) = last_event_id {
            let id = HeaderValue::from_bytes(id).expect("header value");
            request = request.header(HeaderName::from_static(LAST_EVENT_ID), id);
        }
        let mut extensions = Extensions::new();
        extensions.insert(request.build());
        SseContext::new(&Handshake::take(&mut extensions, &Arc::from("/events")).expect("handshake"))
    }

    #[test]
    fn the_last_event_id_is_the_header_of_the_client() {
        assert_eq!(context(Some(b"42")).last_event_id(), Some("42"));
        assert_eq!(context(Some("caf\u{e9}".as_bytes())).last_event_id(), Some("caf\u{e9}"));
    }

    #[test]
    fn a_missing_an_empty_and_an_unreadable_id_are_none() {
        for id in [None, Some(b"".as_slice()), Some(b"\xff".as_slice())] {
            assert_eq!(context(id).last_event_id(), None, "{id:?}");
        }
    }
}
