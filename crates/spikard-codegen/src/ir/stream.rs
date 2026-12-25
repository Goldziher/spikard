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
    /// Address placeholders, and the query and header parameters of the request that opens the
    /// channel.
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

impl Stream {
    /// The messages the application handles with `action`, in the order of [`Stream::messages`].
    ///
    /// Without operations every message may go either way, but server-sent events only leave the
    /// application. A reply that an operation of another channel sends here is not included.
    #[must_use]
    pub fn messages_for(&self, action: StreamAction) -> Vec<&StreamMessage> {
        if self.transport == StreamTransport::ServerSentEvents && action == StreamAction::Receive {
            return Vec::new();
        }
        self.messages
            .iter()
            .filter(|message| {
                self.operations.is_empty()
                    || self
                        .operations
                        .iter()
                        .any(|operation| operation.carries(action).contains(&message.name))
            })
            .collect()
    }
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
    /// The name the message gives itself, which is the event name of a server-sent event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_name: Option<String>,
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

impl StreamOperation {
    /// The names of the messages that go in the direction of `action` on the operation's own channel.
    /// A reply goes against the direction of its operation.
    fn carries(&self, action: StreamAction) -> &[String] {
        if self.action == action {
            return &self.messages;
        }
        self.reply
            .as_ref()
            .filter(|reply| reply.stream.is_none())
            .map_or(&[], |reply| reply.messages.as_slice())
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Type;

    fn stream(transport: StreamTransport, operations: Vec<StreamOperation>) -> Stream {
        let message = |name: &str| StreamMessage {
            name: name.to_owned(),
            declared_name: None,
            content_type: "application/json".to_owned(),
            payload: Schema::new(Type::Any),
            headers: Vec::new(),
            correlation_id: None,
            docs: Docs::default(),
        };
        Stream {
            id: "chat".to_owned(),
            address: "/chat".to_owned(),
            transport,
            servers: Vec::new(),
            pointer: "/channels/chat".to_owned(),
            docs: Docs::default(),
            parameters: Vec::new(),
            messages: vec![message("ask"), message("answer"), message("notice")],
            operations,
            security: Vec::new(),
        }
    }

    fn operation(action: StreamAction, message: &str, reply: Option<StreamReply>) -> StreamOperation {
        StreamOperation {
            id: message.to_owned(),
            action,
            messages: vec![message.to_owned()],
            reply,
            security: Vec::new(),
            docs: Docs::default(),
        }
    }

    fn names(stream: &Stream, action: StreamAction) -> Vec<&str> {
        stream
            .messages_for(action)
            .iter()
            .map(|message| message.name.as_str())
            .collect()
    }

    #[test]
    fn messages_without_operations_go_both_ways_except_events() {
        let socket = stream(StreamTransport::WebSocket, Vec::new());
        assert_eq!(names(&socket, StreamAction::Receive), ["ask", "answer", "notice"]);
        assert_eq!(names(&socket, StreamAction::Send), ["ask", "answer", "notice"]);
        let events = stream(StreamTransport::ServerSentEvents, Vec::new());
        assert!(names(&events, StreamAction::Receive).is_empty());
        assert_eq!(names(&events, StreamAction::Send), ["ask", "answer", "notice"]);
    }

    #[test]
    fn a_reply_goes_against_the_direction_of_its_operation() {
        let reply = |stream: Option<&str>| {
            Some(StreamReply {
                stream: stream.map(str::to_owned),
                messages: vec!["answer".to_owned()],
            })
        };
        let own = stream(
            StreamTransport::WebSocket,
            vec![
                operation(StreamAction::Receive, "ask", reply(None)),
                operation(StreamAction::Send, "notice", None),
            ],
        );
        assert_eq!(names(&own, StreamAction::Receive), ["ask"]);
        assert_eq!(names(&own, StreamAction::Send), ["answer", "notice"]);
        let elsewhere = stream(
            StreamTransport::WebSocket,
            vec![operation(StreamAction::Receive, "ask", reply(Some("other")))],
        );
        assert!(names(&elsewhere, StreamAction::Send).is_empty());
    }
}
