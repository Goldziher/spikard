//! Channels, their parameters and messages.

use std::mem;

use serde_json::Value;

use super::servers::{ServerEntry, transport};
use super::{Frontend, Resolved, Trail, first, text};
use crate::error::{CodegenError, Result};
use crate::frontend::DiagnosticKind;
use crate::frontend::document::{At, Node};
use crate::frontend::naming::pascal;
use crate::ir::{
    Docs, Facets, Header, Parameter, ParameterEncoding, ParameterLocation, ParameterStyle, Schema, SecurityRequirement,
    Stream, StreamMessage, StreamTransport, Type,
};

/// The media type of messages when the document gives none.
const DEFAULT_CONTENT_TYPE: &str = "application/json";

const UNSUPPORTED: &str = "which is not supported; use `ws`, `wss`, `http` or `https`";

/// A channel before its operations are added.
pub(super) struct Channel {
    pub(super) trail: Trail,
    /// The trail of each of the messages of `stream`.
    pub(super) message_trails: Vec<Trail>,
    /// The protocol as the document writes it.
    pub(super) protocol: String,
    pub(super) stream: Stream,
}

impl<'a> Frontend<'a> {
    pub(super) fn channels(&mut self, servers: &[ServerEntry]) -> Result<Vec<Channel>> {
        let mut channels: Vec<Channel> = Vec::new();
        for (id, entry) in self.root.entries_of("channels")? {
            let Some(resolved) = self.resolve(&entry)? else {
                continue;
            };
            let channel = self.channel(id, &resolved, servers)?;
            let same = channels
                .iter()
                .find(|other| other.stream.address == channel.stream.address);
            if let Some(Stream { id: other, address, .. }) = same.map(|other| &other.stream) {
                self.conflict(
                    &resolved.at,
                    format!("the channel `{other}` has the same address `{address}`; one server cannot offer both"),
                );
            }
            channels.push(channel);
        }
        Ok(channels)
    }

    fn channel(&mut self, id: &str, resolved: &Resolved<'a>, servers: &[ServerEntry]) -> Result<Channel> {
        let at = &resolved.at;
        self.schemas.report_keys_except(
            at,
            &[&[
                "address",
                "messages",
                "title",
                "summary",
                "description",
                "servers",
                "parameters",
                "tags",
                "externalDocs",
                "bindings",
            ]],
            "channel key",
        );
        let hint = pascal(id);
        let bindings = self.bindings(at)?;
        let websocket = bindings.iter().any(|(protocol, _)| *protocol == "ws");
        let named = self.servers_of(at, servers)?;
        let offered: Vec<_> = if named.is_empty() {
            servers.iter().collect()
        } else {
            named.clone()
        };
        let (transport, protocol) = choose_transport(id, at, &offered, websocket)?;
        let address = self.address(id, at)?;
        let mut parameters = self.address_parameters(at, &address, &hint)?;
        for (name, binding) in &bindings {
            if *name == "ws" {
                parameters.extend(self.request_parameters(binding, &["query", "headers"], &hint)?);
            } else {
                self.report_binding(name, binding);
            }
        }
        let (message_trails, messages) = self.messages(at, &hint)?.into_iter().unzip();
        Ok(Channel {
            stream: Stream {
                id: id.to_owned(),
                address,
                transport,
                servers: named.iter().filter_map(|entry| entry.server.name.clone()).collect(),
                pointer: at.pointer.clone(),
                docs: self.docs(std::slice::from_ref(at))?,
                parameters,
                messages,
                operations: Vec::new(),
                security: self.channel_security(id, at, &offered)?,
            },
            trail: resolved.trail.clone(),
            message_trails,
            protocol,
        })
    }

    /// The servers a channel names. None means it is on all of them.
    fn servers_of<'s>(&mut self, channel: &At<'a>, servers: &'s [ServerEntry]) -> Result<Vec<&'s ServerEntry>> {
        let mut named: Vec<&ServerEntry> = Vec::new();
        for entry in channel.items_of("servers")? {
            let trail = self.resolve_required(&entry, "a server")?.trail;
            let found = trail.find(servers.iter().map(|server| &server.trail));
            if found.is_empty() {
                return Err(entry.invalid("the server is not one of the document's `servers`"));
            }
            named.extend(found.into_iter().filter_map(|index| servers.get(index)));
        }
        Ok(named)
    }

    /// What a client needs to open the channel. Which server the generated application stands for is not
    /// known, so it asks for what any of them asks for.
    fn channel_security(
        &mut self,
        id: &str,
        at: &At<'a>,
        offered: &[&ServerEntry],
    ) -> Result<Vec<SecurityRequirement>> {
        let mut secured = offered
            .iter()
            .map(|entry| &entry.security)
            .filter(|security| !security.is_empty());
        let Some(security) = secured.next() else {
            return Ok(Vec::new());
        };
        if secured.any(|other| other != security) {
            return Err(at.invalid(format!(
                "the servers of the channel `{id}` have different `security`; name in `servers` those with the same"
            )));
        }
        if offered.iter().any(|entry| entry.security.is_empty()) {
            self.conflict(
                at,
                "only some servers of the channel have `security`; it was applied to the channel",
            );
        }
        Ok(security.clone())
    }

    /// The address with a leading `/`.
    fn address(&mut self, id: &str, at: &At<'a>) -> Result<String> {
        let address = match at.get("address").filter(|address| address.node != &Node::Null) {
            Some(address) => {
                let text = address.string()?;
                if text.contains(['?', '#']) {
                    return Err(address.invalid(
                        "an address has no query and no fragment; describe the query in the `ws` binding of the \
                         channel or the `http` binding of an operation",
                    ));
                }
                text
            }
            None => {
                self.conflict(
                    at,
                    format!("the channel `{id}` has no address; its key was used as the address"),
                );
                id
            }
        };
        Ok(if address.starts_with('/') {
            address.to_owned()
        } else {
            format!("/{address}")
        })
    }

    /// One parameter per placeholder of the address, in the order of the address.
    fn address_parameters(&mut self, channel: &At<'a>, address: &str, hint: &str) -> Result<Vec<Parameter>> {
        let mut parameters: Vec<Parameter> = Vec::new();
        let declared = channel.entries_of("parameters")?;
        let placeholders = address
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name));
        for name in placeholders {
            if parameters.iter().any(|parameter| parameter.name == name) {
                continue;
            }
            let entry = declared.iter().find(|(key, _)| *key == name).map(|(_, entry)| entry);
            let resolved = entry.map(|entry| self.resolve(entry)).transpose()?.flatten();
            let schema = if let Some(resolved) = resolved {
                let hint = resolved
                    .component
                    .as_deref()
                    .map_or_else(|| format!("{hint}{}", pascal(name)), pascal);
                self.parameter_schema(&resolved.at, &hint)?
            } else {
                self.conflict(
                    channel,
                    format!("the address placeholder `{name}` has no parameter; it was treated as a string"),
                );
                Schema::new(Type::String { format: None })
            };
            parameters.push(request_parameter(
                name.to_owned(),
                ParameterLocation::Path,
                true,
                schema,
            ));
        }
        for (name, entry) in &declared {
            if !parameters.iter().any(|parameter| parameter.name == *name) {
                self.conflict(
                    entry,
                    format!("the parameter `{name}` has no placeholder in the address; it was left out"),
                );
            }
        }
        Ok(parameters)
    }

    /// The type of an address parameter: a string, or one of its `enum` values.
    fn parameter_schema(&mut self, at: &At<'a>, hint: &str) -> Result<Schema> {
        const KEYS: &[&str] = &["default", "description", "examples"];
        if let Some(schema) = at.get("schema") {
            self.schemas.report_keys_except(
                at,
                &[&["schema", "description"]],
                "key next to the `schema` of a parameter",
            );
            self.schemas.diagnostics.push(
                DiagnosticKind::VersionMismatch,
                schema.pointer.clone(),
                "the `schema` of a parameter is only defined in AsyncAPI 2; it was applied anyway",
            );
            let mut lowered = self.schemas.lower(&schema, hint)?;
            if let Some(description) = at.opt_string("description")? {
                lowered.facets.docs.description = Some(description);
            }
            return Ok(lowered);
        }
        if at.has("enum") {
            // The other keys mean the same in a schema.
            return self.schemas.lower(at, hint);
        }
        self.schemas.report_keys_except(at, &[KEYS], "parameter key");
        Ok(Schema {
            ty: Type::String { format: None },
            facets: Facets {
                default: at.opt_string("default")?.map(Value::String),
                docs: Docs {
                    description: at.opt_string("description")?,
                    examples: at.strings_of("examples")?.into_iter().map(Value::String).collect(),
                    ..Docs::default()
                },
                ..Facets::default()
            },
        })
    }

    /// The query and header parameters in a `ws` or `http` binding of the request that opens a channel.
    /// `keys` are the ones of `query` and `headers` that the binding has.
    pub(super) fn request_parameters(
        &mut self,
        binding: &At<'a>,
        keys: &[&'static str],
        hint: &str,
    ) -> Result<Vec<Parameter>> {
        let Some(Resolved { at, .. }) = self.resolve(binding)? else {
            return Ok(Vec::new());
        };
        self.schemas
            .report_keys_except(&at, &[&["method", "bindingVersion"], keys], "binding key");
        if let Some(method) = at.get("method")
            && !method.string()?.eq_ignore_ascii_case("GET")
        {
            self.unsupported(
                &method,
                "the channel is opened with a `GET` request; the method was left out",
            );
        }
        let mut parameters = Vec::new();
        for key in keys {
            let Some(schema) = at.get(key) else {
                continue;
            };
            let location = if *key == "query" {
                ParameterLocation::Query
            } else {
                ParameterLocation::Header
            };
            for member in self.members(&schema, hint)? {
                let mut parameter = request_parameter(member.name, location, member.required, member.schema);
                parameter.docs = member.docs;
                parameters.push(parameter);
            }
        }
        Ok(parameters)
    }

    /// The properties of an object schema that stands for headers or query parameters.
    fn members(&mut self, schema: &At<'a>, hint: &str) -> Result<Vec<Header>> {
        let Some(resolved) = self.resolve(schema)? else {
            return Ok(Vec::new());
        };
        let Some(at) = self.schema_of(&resolved.at)? else {
            return Ok(Vec::new());
        };
        self.schemas.report_keys_except(
            &at,
            &[&["type", "properties", "required", "title", "description", "examples"]],
            "keyword of a schema whose properties are headers or parameters",
        );
        if at.opt_string("type")?.is_some_and(|name| name != "object") {
            return Err(at.invalid("expected an object schema"));
        }
        let required = at.strings_of("required")?;
        let mut members = Vec::new();
        for (name, property) in at.entries_of("properties")? {
            let mut schema = self.schemas.lower(&property, &format!("{hint}{}", pascal(name)))?;
            members.push(Header {
                name: name.to_owned(),
                required: required.iter().any(|other| other == name),
                content_type: None,
                docs: mem::take(&mut schema.facets.docs),
                schema,
            });
        }
        for name in required {
            if !members.iter().any(|member| member.name == name) {
                members.push(Header {
                    name,
                    required: true,
                    content_type: None,
                    schema: Schema::new(Type::Any),
                    docs: Docs::default(),
                });
            }
        }
        Ok(members)
    }

    fn messages(&mut self, channel: &At<'a>, hint: &str) -> Result<Vec<(Trail, StreamMessage)>> {
        let mut messages = Vec::new();
        for (key, entry) in channel.entries_of("messages")? {
            if let Some(resolved) = self.resolve(&entry)? {
                messages.push((resolved.trail.clone(), self.message(key, &resolved, hint)?));
            }
        }
        Ok(messages)
    }

    fn message(&mut self, key: &str, resolved: &Resolved<'a>, channel_hint: &str) -> Result<StreamMessage> {
        const KEYS: &[&str] = &[
            "headers",
            "correlationId",
            "contentType",
            "name",
            "title",
            "summary",
            "description",
            "tags",
            "externalDocs",
            "bindings",
            "examples",
        ];
        let layers = self.layers(&resolved.at)?;
        // A message component is shared by channels, so it names its own types.
        let hint = resolved
            .component
            .as_deref()
            .map_or_else(|| format!("{channel_hint}{}", pascal(key)), pascal);
        let mut headers: Vec<Header> = Vec::new();
        for (index, layer) in layers.iter().enumerate() {
            let own: &[&str] = if index == 0 { &["payload", "traits"] } else { &[] };
            self.schemas.report_keys_except(layer, &[KEYS, own], "message key");
            self.report_bindings(layer)?;
            if let Some(schema) = layer.get("headers") {
                for header in self.members(&schema, &format!("{hint}Header"))? {
                    if !headers.iter().any(|other| other.name == header.name) {
                        headers.push(header);
                    }
                }
            }
        }
        let mut docs = self.docs(&layers)?;
        docs.examples = self.message_examples(&layers)?;
        Ok(StreamMessage {
            name: key.to_owned(),
            declared_name: text(&layers, "name")?,
            content_type: match text(&layers, "contentType")? {
                Some(content_type) => content_type,
                None => self
                    .root
                    .opt_string("defaultContentType")?
                    .unwrap_or_else(|| DEFAULT_CONTENT_TYPE.to_owned()),
            },
            payload: self.payload(&resolved.at, &hint)?,
            headers,
            correlation_id: self.correlation_id(&layers)?,
            docs,
        })
    }

    fn payload(&mut self, message: &At<'a>, hint: &str) -> Result<Schema> {
        let schema = match message.get("payload") {
            Some(payload) => self.schema_of(&payload)?,
            None => None,
        };
        schema.map_or_else(
            || Ok(Schema::new(Type::Any)),
            |schema| self.schemas.lower(&schema, hint),
        )
    }

    /// The payloads of the examples.
    fn message_examples(&mut self, layers: &[At<'a>]) -> Result<Vec<Value>> {
        let examples = first(layers, "examples").map_or_else(|| Ok(Vec::new()), |at| at.items())?;
        let mut payloads = Vec::new();
        for example in examples {
            self.schemas.report_keys_except(
                &example,
                &[&["headers", "payload", "name", "summary"]],
                "message example key",
            );
            payloads.extend(example.get("payload").map(|payload| payload.node.to_value()));
        }
        Ok(payloads)
    }

    fn correlation_id(&mut self, layers: &[At<'a>]) -> Result<Option<String>> {
        let Some(entry) = first(layers, "correlationId") else {
            return Ok(None);
        };
        let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
            return Ok(None);
        };
        self.schemas
            .report_keys_except(&at, &[&["description", "location"]], "correlation id key");
        at.required_string("location").map(Some)
    }
}

/// The transport and the protocol of a channel on the servers in `offered`.
fn choose_transport(
    id: &str,
    at: &At<'_>,
    offered: &[&ServerEntry],
    websocket: bool,
) -> Result<(StreamTransport, String)> {
    let mut chosen: Option<(StreamTransport, String)> = None;
    for entry in offered {
        let protocol = &entry.protocol;
        let found = transport(protocol, websocket).ok_or_else(|| CodegenError::UnsupportedProtocol {
            channel: id.to_owned(),
            protocol: protocol.clone(),
            reason: UNSUPPORTED,
        })?;
        match &chosen {
            None => chosen = Some((found, protocol.clone())),
            Some((other, first)) if *other != found => {
                return Err(at.invalid(format!(
                    "the channel `{id}` is offered over both `{first}` and `{protocol}`; name in `servers` those of \
                     one transport"
                )));
            }
            Some(_) => {}
        }
    }
    chosen
        .or_else(|| websocket.then(|| (StreamTransport::WebSocket, "ws".to_owned())))
        .ok_or_else(|| {
            at.invalid(format!(
                "the protocol of the channel `{id}` is unknown; declare a server with a `protocol`"
            ))
        })
}

/// A parameter of the request that opens a channel. The documentation of `schema` describes the
/// parameter, so it moves there.
fn request_parameter(name: String, location: ParameterLocation, required: bool, mut schema: Schema) -> Parameter {
    let style = if location == ParameterLocation::Query {
        ParameterStyle::Form
    } else {
        ParameterStyle::Simple
    };
    Parameter {
        name,
        location,
        required,
        docs: mem::take(&mut schema.facets.docs),
        schema,
        encoding: ParameterEncoding::Styled {
            style,
            explode: style == ParameterStyle::Form,
            allow_reserved: false,
            allow_empty_value: false,
        },
    }
}
