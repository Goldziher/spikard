//! Message channels, described by `AsyncAPI`.

use serde::Serialize;

use super::{Docs, Header, Parameter, Schema, SecurityRequirement};

/// A long-lived endpoint that carries typed messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stream {
    /// The channel's key in the document. Untrusted spec text.
    pub id: String,
    /// The address template, such as `/chat/{room}`.
    pub address: String,
    pub transport: StreamTransport,
    /// Names of the [`Server`](super::Server)s that offer the channel. Empty means all of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<String>,
    /// JSON Pointer to the channel in the source document.
    pub pointer: String,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
    /// Address placeholders, and the query and header parameters of a `WebSocket` handshake.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
    pub messages: Vec<StreamMessage>,
    /// What the application does on the channel. Empty when the document declares only messages,
    /// which leaves their direction open.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<StreamOperation>,
    /// Requirements to open the channel, with the same meaning as
    /// [`Operation::security`](super::Operation::security).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub security: Vec<SecurityRequirement>,
}

/// The protocol of a [`Stream`]. A front end rejects a channel with any other protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamTransport {
    WebSocket,
    ServerSentEvents,
}

/// A message a [`Stream`] carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamMessage {
    /// The message's key in its channel. Untrusted spec text.
    pub name: String,
    pub content_type: String,
    pub payload: Schema,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
    /// Runtime expression that locates the correlation id, such as `$message.header#/id`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<String>,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}

/// Something the application does with a [`Stream`]'s messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamOperation {
    /// The operation's key in the document. Untrusted spec text.
    pub id: String,
    pub action: StreamAction,
    /// Names of the [`StreamMessage`]s it handles.
    pub messages: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<StreamReply>,
    /// Requirements in addition to [`Stream::security`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub security: Vec<SecurityRequirement>,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}

/// The direction of a [`StreamOperation`], seen from the application the document describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamAction {
    Send,
    Receive,
}

/// The reply to a [`StreamOperation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamReply {
    /// [`Stream::id`] of the channel that carries the reply, when it is not the operation's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<String>,
    /// Names of the reply messages.
    pub messages: Vec<String>,
}
