//! What the application does on its channels.

use std::collections::HashMap;

use super::channels::Channel;
use super::{Frontend, Resolved, first};
use crate::error::{CodegenError, Result};
use crate::frontend::document::At;
use crate::frontend::naming::pascal;
use crate::ir::{SecurityRequirement, Stream, StreamAction, StreamOperation, StreamReply, StreamTransport};

const ONLY_RECEIVES: &str = "over which only server-sent events are supported, but the application sends nothing on it";

impl<'a> Frontend<'a> {
    /// Add the operations to their channels.
    pub(super) fn operations(&mut self, mut channels: Vec<Channel>) -> Result<Vec<Stream>> {
        let mut receiving = Vec::new();
        let mut inherited = HashMap::new();
        for (id, entry) in self.root.entries_of("operations")? {
            // An operation can hold the security of its channel, so it is never left out.
            let at = self.resolve_required(&entry, "an operation")?.at;
            let Some(index) = self.channel_of(&at.required("channel")?, &channels)? else {
                continue;
            };
            let action = action(&at.required("action")?)?;
            let layers = self.layers(&at)?;
            for (position, layer) in layers.iter().enumerate() {
                self.check_operation(layer, position == 0);
            }
            if let Some(channel) = channels.get_mut(index) {
                self.operation_bindings(&layers, &mut channel.stream)?;
            }
            let security = self.requirements(first(&layers, "security"))?;
            let events = channels
                .get(index)
                .is_some_and(|channel| channel.stream.transport == StreamTransport::ServerSentEvents);
            if events && action == StreamAction::Receive {
                receiving.push(index);
                let kept = if security.is_empty() {
                    ""
                } else {
                    ", but its `security` was applied to the channel"
                };
                self.unsupported(
                    &at,
                    format!(
                        "the application cannot receive over server-sent events; the operation `{id}` was left out{kept}"
                    ),
                );
                if let Some(channel) = channels.get_mut(index) {
                    let inherited = inherited.entry(index).or_default();
                    inherit_security(&at, security, inherited, &mut channel.stream)?;
                }
                continue;
            }
            let operation = StreamOperation {
                id: id.to_owned(),
                action,
                messages: self.messages_of(&at, index, &channels)?,
                reply: self.reply(&at, index, &channels)?,
                security,
                docs: self.docs(&layers)?,
            };
            if let Some(channel) = channels.get_mut(index) {
                channel.stream.operations.push(operation);
            }
        }
        for channel in receiving.into_iter().filter_map(|index| channels.get(index)) {
            if channel.stream.operations.is_empty() {
                return Err(CodegenError::UnsupportedProtocol {
                    channel: channel.stream.id.clone(),
                    protocol: channel.protocol.clone(),
                    reason: ONLY_RECEIVES,
                });
            }
        }
        Ok(channels.into_iter().map(|channel| channel.stream).collect())
    }

    /// Report the keys of an operation, or of a trait of one, that are not read.
    fn check_operation(&mut self, layer: &At<'a>, itself: bool) {
        let own: &[&str] = if itself {
            &["action", "channel", "messages", "reply", "traits"]
        } else {
            &[]
        };
        self.schemas.report_keys_except(
            layer,
            &[
                &[
                    "title",
                    "summary",
                    "description",
                    "security",
                    "tags",
                    "externalDocs",
                    "bindings",
                ],
                own,
            ],
            "operation key",
        );
    }

    /// Add the parameters in the `http` binding of an operation over server-sent events: it describes the
    /// request that opens the stream.
    fn operation_bindings(&mut self, layers: &[At<'a>], stream: &mut Stream) -> Result<()> {
        for layer in layers {
            for (protocol, binding) in self.bindings(layer)? {
                if protocol != "http" || stream.transport != StreamTransport::ServerSentEvents {
                    self.report_binding(protocol, &binding);
                    continue;
                }
                for parameter in self.request_parameters(&binding, &["query"], &pascal(&stream.id))? {
                    let known = stream
                        .parameters
                        .iter()
                        .any(|other| other.name == parameter.name && other.location == parameter.location);
                    if !known {
                        stream.parameters.push(parameter);
                    }
                }
            }
        }
        Ok(())
    }

    /// The index of the channel a reference leads to. `None` means it was left out, which is reported.
    fn channel_of(&mut self, reference: &At<'a>, channels: &[Channel]) -> Result<Option<usize>> {
        let Some(Resolved { trail, .. }) = self.resolve(reference)? else {
            return Ok(None);
        };
        let found = trail.find(&channels.iter().map(|channel| &channel.trail));
        if found.is_empty() {
            return Err(reference.invalid("the channel is not one of the document's `channels`"));
        }
        Ok(found.first().copied())
    }

    /// The names of the messages `owner`, an operation or a reply, uses of a channel. It uses all of them
    /// unless it lists some.
    fn messages_of(&mut self, owner: &At<'a>, channel: usize, channels: &[Channel]) -> Result<Vec<String>> {
        let Some(Channel {
            stream, message_trails, ..
        }) = channels.get(channel)
        else {
            return Ok(Vec::new());
        };
        let name_of = |index: usize| stream.messages.get(index).map(|message| message.name.clone());
        let Some(list) = owner.get("messages") else {
            return Ok((0..stream.messages.len()).filter_map(name_of).collect());
        };
        let mut names: Vec<String> = Vec::new();
        for reference in list.items()? {
            let Some(Resolved { trail, .. }) = self.resolve(&reference)? else {
                continue;
            };
            let found = trail.find(&message_trails.iter());
            if found.is_empty() {
                return Err(reference.invalid(format!("the message is not one of the channel `{}`", stream.id)));
            }
            for name in found.into_iter().filter_map(name_of) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        Ok(names)
    }

    fn reply(&mut self, operation: &At<'a>, channel: usize, channels: &[Channel]) -> Result<Option<StreamReply>> {
        let Some(entry) = operation.get("reply") else {
            return Ok(None);
        };
        let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
            return Ok(None);
        };
        self.schemas
            .report_keys_except(&at, &[&["address", "channel", "messages"]], "reply key");
        if let Some(address) = at.get("address") {
            self.unsupported(&address, "the address of a reply is found at run time; it was left out");
        }
        let target = match at.get("channel") {
            Some(reference) => match self.channel_of(&reference, channels)? {
                Some(index) => index,
                None => return Ok(None),
            },
            None => channel,
        };
        let Some(stream) = channels.get(target).map(|channel| &channel.stream) else {
            return Ok(None);
        };
        if target == channel && stream.transport == StreamTransport::ServerSentEvents {
            self.unsupported(
                &at,
                "a client cannot reply to a server-sent event; the reply was left out",
            );
            return Ok(None);
        }
        Ok(Some(StreamReply {
            stream: (target != channel).then(|| stream.id.clone()),
            messages: self.messages_of(&at, target, channels)?,
        }))
    }
}

/// Require for the whole `stream` what the operation `at` requires, which is left out itself. `inherited`
/// is what `stream` got from other operations this way.
fn inherit_security(
    at: &At<'_>,
    security: Vec<SecurityRequirement>,
    inherited: &mut Vec<SecurityRequirement>,
    stream: &mut Stream,
) -> Result<()> {
    if security.is_empty() || *inherited == security {
        return Ok(());
    }
    if !inherited.is_empty() {
        return Err(at.invalid(format!(
            "the operations that receive on the channel `{}` have different `security`, but one request opens it for all of them",
            stream.id
        )));
    }
    stream.security = all_of(&stream.security, &security);
    *inherited = security;
    Ok(())
}

/// The alternatives that satisfy both lists. An empty list requires nothing.
fn all_of(left: &[SecurityRequirement], right: &[SecurityRequirement]) -> Vec<SecurityRequirement> {
    if left.is_empty() {
        return right.to_vec();
    }
    left.iter()
        .flat_map(|first| right.iter().map(move |second| both(first, second)))
        .collect()
}

fn both(first: &SecurityRequirement, second: &SecurityRequirement) -> SecurityRequirement {
    let mut merged = first.clone();
    for added in &second.schemes {
        if let Some(known) = merged.schemes.iter_mut().find(|known| known.scheme == added.scheme) {
            for scope in &added.scopes {
                if !known.scopes.contains(scope) {
                    known.scopes.push(scope.clone());
                }
            }
        } else {
            merged.schemes.push(added.clone());
        }
    }
    merged
}

fn action(at: &At<'_>) -> Result<StreamAction> {
    match at.string()? {
        "send" => Ok(StreamAction::Send),
        "receive" => Ok(StreamAction::Receive),
        other => Err(at.invalid(format!("unknown action `{other}`; expected `send` or `receive`"))),
    }
}
