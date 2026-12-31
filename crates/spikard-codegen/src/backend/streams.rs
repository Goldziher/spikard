//! What the templates of the message channels read.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use super::addresses::{self, Plan};
use super::client::is_sendable;
use super::sample::Sampler;
use super::{Profile, schema, union, url};
use crate::escape::{Escaped, IdentifierKind, Scope};
use crate::frontend::{DiagnosticKind, Diagnostics};
use crate::ir::{
    Api, MediaKind, ParameterLocation, Schema, Stream, StreamAction, StreamMessage, StreamTransport, Type,
};

/// What a language can express of a message channel, and the names its templates use.
pub(super) struct Streams {
    pub(super) template: &'static str,
    /// The files of a project. The models come from the template of the profile.
    pub(super) files: &'static [super::File],
    /// Types that the template declares or imports.
    pub(super) reserved_types: &'static [&'static str],
    /// Functions and variables that the template declares or imports.
    pub(super) reserved_functions: &'static [&'static str],
    /// Whether the released package has the interface that the template uses.
    pub(super) is_available: bool,
    /// Whether a channel with security requirements has code, whose handler has to check them.
    pub(super) has_request: bool,
    /// Whether a WebSocket handler can send a message that answers none.
    pub(super) has_push: bool,
}

/// A channel that the application serves.
#[derive(Serialize)]
pub(super) struct StreamView {
    /// The function that handles the channel.
    name: Escaped,
    /// The type of the messages that the application sends.
    message_name: Escaped,
    /// The type that connects the handler to the runtime.
    channel_name: Escaped,
    /// The interface of the handler of one connection.
    handler_name: Escaped,
    /// The type of the handler of one connection.
    connection_name: Escaped,
    /// `websocket` or `sse`.
    kind: &'static str,
    address: String,
    docs: Option<String>,
    /// What clients send.
    received: Vec<MessageView>,
    /// What the application sends.
    sent: Vec<MessageView>,
    /// JSON Schemas of both, as JSON.
    received_schema: Option<String>,
    sent_schema: Option<String>,
    /// `None` when no value for a parameter or a message could be made up.
    test: Option<TestView>,
}

#[derive(Serialize)]
struct MessageView {
    /// The key in the document.
    id: String,
    variant: Escaped,
    /// The model of the payload. `None` for a payload without a name.
    model: Option<Escaped>,
    /// The name of `model` for a comment. A template cannot join an [`Escaped`] with other text.
    model_text: Option<String>,
    /// The event name of a server-sent event.
    event: Option<String>,
}

/// How a test opens the channel and exchanges one message.
#[derive(Serialize)]
struct TestView {
    /// The address with a value for every parameter.
    path: String,
    /// The message of the client, as JSON. `None` when the application sends first.
    message: Option<String>,
}

/// The channels of `api` that `profile` has code for. `models` has the names of the types in the
/// document, which `type_names` holds already.
pub(super) fn views(
    api: &Api,
    profile: &Profile,
    models: &HashMap<&str, Escaped>,
    type_names: &mut Scope,
    diagnostics: &mut Diagnostics,
) -> Vec<StreamView> {
    let streams = &profile.streams;
    for name in streams.reserved_types {
        type_names.reserve(name);
    }
    let mut functions = Scope::new(profile.language);
    for name in streams.reserved_functions {
        functions.reserve(name);
    }
    if !streams.is_available && !api.streams.is_empty() {
        diagnostics.push(
            DiagnosticKind::Unsupported,
            "/channels",
            format!(
                "the {} package has no `app.websocket` and no `app.sse` yet, so the generated application does not start",
                profile.language.as_str()
            ),
        );
    }
    let mut builder = Builder {
        api,
        profile,
        models,
        diagnostics,
    };
    api.streams
        .iter()
        .zip(addresses::plans(&api.streams, streams))
        .filter_map(|(stream, plan)| builder.stream(stream, plan, &mut functions, type_names))
        .collect()
}

struct Builder<'a, 'd> {
    api: &'a Api,
    profile: &'a Profile,
    models: &'a HashMap<&'a str, Escaped>,
    diagnostics: &'d mut Diagnostics,
}

impl Builder<'_, '_> {
    fn unsupported(&mut self, stream: &Stream, message: impl Into<String>) {
        self.diagnostics
            .push(DiagnosticKind::Unsupported, stream.pointer.as_str(), message);
    }

    fn stream(&mut self, stream: &Stream, plan: Plan, functions: &mut Scope, types: &mut Scope) -> Option<StreamView> {
        let received = stream.messages_for(StreamAction::Receive);
        let sent = stream.messages_for(StreamAction::Send);
        self.report_replies(stream);
        for note in plan.notes {
            self.unsupported(stream, note);
        }
        if !plan.has_code {
            return None;
        }
        self.report_request(stream);
        for message in received.iter().chain(&sent) {
            if MediaKind::of(&message.content_type) != MediaKind::Json {
                self.unsupported(
                    stream,
                    format!(
                        "the message `{}` has the content type `{}`, but the generated code sends and reads JSON",
                        message.name, message.content_type
                    ),
                );
            }
            if !message.headers.is_empty() {
                self.unsupported(
                    stream,
                    format!("the headers of the message `{}` are not checked", message.name),
                );
            }
        }
        Some(StreamView {
            name: functions.claim(&stream.id, IdentifierKind::Function),
            message_name: types.claim(&format!("{} message", stream.id), IdentifierKind::Type),
            channel_name: types.claim(&format!("{} channel", stream.id), IdentifierKind::Type),
            handler_name: types.claim(&format!("{} handler", stream.id), IdentifierKind::Type),
            connection_name: types.claim(&format!("{} connection", stream.id), IdentifierKind::Type),
            kind: match stream.transport {
                StreamTransport::WebSocket => "websocket",
                StreamTransport::ServerSentEvents => "sse",
            },
            address: stream.address.clone(),
            docs: super::view::documentation(&stream.docs, None),
            test: self.test(stream, &received),
            received_schema: self.schema(&received),
            sent_schema: self.schema(&sent),
            received: self.messages(&received),
            sent: self.messages(&sent),
        })
    }

    /// Report the replies that go to another channel, whose handler does not know of them.
    fn report_replies(&mut self, stream: &Stream) {
        for operation in &stream.operations {
            let target = operation.reply.as_ref().and_then(|reply| reply.stream.as_ref());
            if let Some(target) = target {
                self.unsupported(
                    stream,
                    format!(
                        "the operation `{}` replies on the channel `{target}`; the generated code does not send the reply",
                        operation.id
                    ),
                );
            }
        }
    }

    /// Report what the document says about the request that opens the channel.
    fn report_request(&mut self, stream: &Stream) {
        // Without `has_request`, a channel with security requirements has no code at all.
        if self.profile.streams.has_request && addresses::is_secured(stream) {
            self.unsupported(
                stream,
                "the security requirements of this channel are not checked; its handler has to do it",
            );
        }
        if !stream.parameters.is_empty() {
            self.unsupported(stream, "the parameters of this channel are not validated");
        }
    }

    fn messages(&self, messages: &[&StreamMessage]) -> Vec<MessageView> {
        let mut variants = Scope::new(self.profile.language);
        messages
            .iter()
            .map(|message| {
                let model = self.model(&message.payload);
                MessageView {
                    id: message.name.clone(),
                    variant: variants.claim(&message.name, IdentifierKind::Variant),
                    model_text: model.as_ref().map(ToString::to_string),
                    model,
                    event: message.declared_name.clone(),
                }
            })
            .collect()
    }

    fn model(&self, payload: &Schema) -> Option<Escaped> {
        let Type::Named { name } = &payload.ty else {
            return None;
        };
        if payload.facets.nullable || union::is_nullable(self.api, &payload.ty) {
            return None;
        }
        self.models.get(name.as_str()).cloned()
    }

    fn schema(&self, messages: &[&StreamMessage]) -> Option<String> {
        (!messages.is_empty())
            .then(|| schema::any_of(self.api, messages.iter().map(|message| &message.payload)).to_string())
    }

    fn test(&self, stream: &Stream, received: &[&StreamMessage]) -> Option<TestView> {
        let sampler = Sampler::new(self.api);
        let mut path = stream.address.clone();
        for parameter in &stream.parameters {
            match parameter.location {
                ParameterLocation::Path => {
                    let value = sampler.parameter(parameter, |value| is_sendable(parameter, value))?;
                    let value = match value {
                        Value::String(text) => text,
                        value @ (Value::Bool(_) | Value::Number(_)) => value.to_string(),
                        _ => return None,
                    };
                    let placeholder = format!("{{{}}}", parameter.name);
                    path = path.replace(&placeholder, &url::segment(&value));
                }
                _ if parameter.required => return None,
                _ => {}
            }
        }
        let message = if received.is_empty() {
            None
        } else {
            let message = received.iter().find_map(|message| sampler.message(message))?;
            Some(message.to_string())
        };
        Some(TestView { path, message })
    }
}
