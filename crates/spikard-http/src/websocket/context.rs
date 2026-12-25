//! What the factory of a WebSocket route knows about a connection.

use crate::RequestData;
use crate::connection::{Cancellation, ConnectionId, Handshake};
use std::fmt;

/// A connection that a client asks for.
#[derive(Clone)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct WebSocketContext {
    request: RequestData,
    connection_id: ConnectionId,
    cancellation: Cancellation,
    protocol: Option<String>,
}

impl WebSocketContext {
    pub(super) fn new(handshake: &Handshake, protocol: Option<String>) -> Self {
        Self {
            request: handshake.request.clone(),
            connection_id: handshake.id,
            cancellation: handshake.cancellation.clone(),
            protocol,
        }
    }

    /// The request of the handshake: its path parameters, query, headers, cookies and claims
    #[must_use]
    pub const fn request(&self) -> &RequestData {
        &self.request
    }

    /// The number of the connection
    #[must_use]
    pub const fn connection_id(&self) -> ConnectionId {
        self.connection_id
    }

    /// Fires when the connection is over. A task that the handler starts can wait for it.
    #[must_use]
    pub const fn cancellation(&self) -> &Cancellation {
        &self.cancellation
    }

    /// The subprotocol that the server chose from those that the client offers
    #[must_use]
    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }
}

/// Leaves the request out, because its headers can hold credentials.
impl fmt::Debug for WebSocketContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSocketContext")
            .field("connection_id", &self.connection_id)
            .field("protocol", &self.protocol)
            .finish_non_exhaustive()
    }
}
