//! Finds the messages of a channel in an `AsyncAPI` 3 document.
//!
//! It reads the JSON document itself, because the types of `asyncapiv3` drop fields that they do not know.

use super::{AsyncApiError, decode_pointer_segment};
use serde_json::{Map, Value};
use std::collections::HashSet;

/// How many references to references are followed. A cycle ends here.
const MAX_REFERENCE_CHAIN: usize = 32;

/// The start of each `schemaFormat` that is JSON Schema, or JSON Schema with more annotations.
const JSON_SCHEMA_FORMATS: [&str; 4] = [
    "application/vnd.aai.asyncapi",
    "application/vnd.oai.openapi",
    "application/schema+json",
    "application/schema+yaml",
];

#[derive(Clone, Copy)]
pub(super) struct Document<'a>(&'a Value);

/// A value of the document with the JSON Pointer to it.
#[derive(Clone)]
pub(super) struct Node<'a> {
    pointer: String,
    value: &'a Value,
}

pub(super) struct Message {
    /// The `name` of the message, or its key in the channel
    pub(super) name: String,
    /// The schema of the payload, which needs nothing else of the document. `None` allows every payload.
    pub(super) schema: Option<Value>,
}

pub(super) enum ChannelMessages {
    /// No operation uses the channel, so the document does not say who sends a message
    Undirected(Vec<Message>),
    Directed {
        inbound: Vec<Message>,
        outbound: Vec<Message>,
    },
}

/// One use of a channel by an operation: the operation itself or its reply.
struct Use<'a> {
    channel: String,
    receives: bool,
    /// `None` is every message of the channel
    messages: Option<Vec<Node<'a>>>,
}

impl<'a> Node<'a> {
    fn new(parent: &str, key: &str, value: &'a Value) -> Self {
        let key = key.replace('~', "~0").replace('/', "~1");
        Self {
            pointer: format!("{parent}/{key}"),
            value,
        }
    }

    /// The name of the value in its parent
    pub(super) fn key(&self) -> String {
        decode_pointer_segment(self.pointer.rsplit('/').next().unwrap_or_default())
    }

    pub(super) const fn value(&self) -> &'a Value {
        self.value
    }

    fn member(&self, key: &str) -> Option<Self> {
        self.value.get(key).map(|value| Self::new(&self.pointer, key, value))
    }

    fn text(&self, key: &str) -> Option<&'a str> {
        self.value.get(key).and_then(Value::as_str)
    }

    fn reference(&self) -> Option<&'a str> {
        self.text("$ref")
    }

    fn children(&self) -> Vec<Self> {
        let child = |key: &str, value| Self::new(&self.pointer, key, value);
        match self.value {
            Value::Object(members) => members.iter().map(|(key, value)| child(key, value)).collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(index, value)| child(&index.to_string(), value))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The messages of a channel, by their keys
    pub(super) fn messages(&self) -> Vec<Self> {
        self.member("messages")
            .map_or_else(Vec::new, |messages| messages.children())
    }
}

impl<'a> Document<'a> {
    pub(super) const fn new(document: &'a Value) -> Self {
        Self(document)
    }

    /// Fail for a document of another version, whose channels mean something else.
    pub(super) fn check_version(self) -> Result<(), AsyncApiError> {
        match self.root().text("asyncapi") {
            Some(version) if version.starts_with("3.") => Ok(()),
            version => Err(AsyncApiError::InvalidDocument(format!(
                "its `asyncapi` version is {}",
                version.unwrap_or("missing")
            ))),
        }
    }

    pub(super) fn channel(self, name: &str) -> Result<Node<'a>, AsyncApiError> {
        let channel = self
            .root()
            .member("channels")
            .and_then(|channels| channels.member(name))
            .ok_or_else(|| AsyncApiError::UnknownChannel(name.to_string()))?;
        self.resolve(channel)
    }

    /// The messages of `channel` by the direction in which the operations of the document use them.
    pub(super) fn channel_messages(self, channel: &Node<'a>) -> Result<ChannelMessages, AsyncApiError> {
        let operations = self.root().member("operations");
        let mut is_used = false;
        let mut inbound: Vec<Node<'a>> = Vec::new();
        let mut outbound: Vec<Node<'a>> = Vec::new();

        for operation in operations.map_or_else(Vec::new, |operations| operations.children()) {
            for used in self.uses(&self.resolve(operation)?)? {
                if used.channel != channel.pointer {
                    continue;
                }
                is_used = true;
                let direction = if used.receives { &mut inbound } else { &mut outbound };
                for message in used.messages.unwrap_or_else(|| channel.messages()) {
                    if direction.iter().all(|known| known.pointer != message.pointer) {
                        direction.push(message);
                    }
                }
            }
        }

        if is_used {
            Ok(ChannelMessages::Directed {
                inbound: self.read_messages(inbound)?,
                outbound: self.read_messages(outbound)?,
            })
        } else {
            self.read_messages(channel.messages()).map(ChannelMessages::Undirected)
        }
    }

    fn read_messages(self, messages: Vec<Node<'a>>) -> Result<Vec<Message>, AsyncApiError> {
        messages.into_iter().map(|message| self.message(message)).collect()
    }

    /// Read the message at `node`, which can be a reference.
    pub(super) fn message(self, node: Node<'a>) -> Result<Message, AsyncApiError> {
        let key = node.key();
        let message = self.resolve(node)?;
        let name = message.text("name").map_or(key, ToString::to_string);
        let schema = message
            .member("payload")
            .map(|payload| self.payload_schema(&payload, &name))
            .transpose()?;
        Ok(Message { name, schema })
    }

    fn payload_schema(self, payload: &Node<'a>, message: &str) -> Result<Value, AsyncApiError> {
        let invalid = |reason: String| AsyncApiError::InvalidSchema {
            message: message.to_string(),
            reason,
        };
        let target = self.resolve(payload.clone())?;
        let Some(format) = target.text("schemaFormat") else {
            // Not `target`: a schema can have more keywords next to its `$ref`. ~keep
            return Ok(self.bundle(payload));
        };
        if !JSON_SCHEMA_FORMATS.iter().any(|known| format.starts_with(known)) {
            return Err(invalid(format!("the schema format {format:?} is not JSON Schema")));
        }
        let schema = target
            .member("schema")
            .ok_or_else(|| invalid("`schema` is missing next to `schemaFormat`".to_string()))?;
        Ok(self.bundle(&schema))
    }

    /// The use of a channel by `operation`, and by its reply, which goes in the other direction.
    fn uses(self, operation: &Node<'a>) -> Result<Vec<Use<'a>>, AsyncApiError> {
        let invalid =
            |what: &str| AsyncApiError::InvalidDocument(format!("operation {:?} has no {what}", operation.key()));
        let receives = match operation.text("action") {
            Some("receive") => true,
            Some("send") => false,
            _ => return Err(invalid("action `send` or `receive`")),
        };
        let channel = operation.member("channel").ok_or_else(|| invalid("channel"))?;
        let channel = self.resolve(channel)?.pointer;

        let mut uses = vec![Use {
            channel: channel.clone(),
            receives,
            messages: self.listed_messages(operation)?,
        }];
        if let Some(reply) = operation.member("reply") {
            let reply = self.resolve(reply)?;
            let channel = match reply.member("channel") {
                Some(channel) => self.resolve(channel)?.pointer,
                None => channel,
            };
            uses.push(Use {
                channel,
                receives: !receives,
                messages: self.listed_messages(&reply)?,
            });
        }
        Ok(uses)
    }

    /// The messages that an operation or a reply selects, each under its name in the channel.
    fn listed_messages(self, holder: &Node<'a>) -> Result<Option<Vec<Node<'a>>>, AsyncApiError> {
        let Some(messages) = holder.member("messages") else {
            return Ok(None);
        };
        let listed = messages.children().into_iter().map(|entry| {
            let reference = entry.reference();
            reference.map_or(Ok(entry), |reference| self.target(reference))
        });
        listed.collect::<Result<_, _>>().map(Some)
    }

    const fn root(self) -> Node<'a> {
        Node {
            pointer: String::new(),
            value: self.0,
        }
    }

    /// What `reference` points to, which can be a reference again.
    pub(super) fn target(self, reference: &str) -> Result<Node<'a>, AsyncApiError> {
        local_pointer(reference)
            .and_then(|pointer| {
                let value = self.0.pointer(&pointer)?;
                Some(Node { pointer, value })
            })
            .ok_or_else(|| AsyncApiError::UnresolvedReference(reference.to_string()))
    }

    /// Follow references until there is a value.
    pub(super) fn resolve(self, mut node: Node<'a>) -> Result<Node<'a>, AsyncApiError> {
        for _ in 0..MAX_REFERENCE_CHAIN {
            let Some(reference) = node.reference() else {
                return Ok(node);
            };
            node = self.target(reference)?;
        }
        Err(AsyncApiError::UnresolvedReference(local_reference(&node.pointer)))
    }

    /// A schema that refers to `schema` and holds everything that `schema` refers to, each part at its place in the
    /// document. So no reference changes, and a schema can refer to itself.
    ///
    /// A reference without a target stays as it is, and compiling the schema reports it.
    fn bundle(self, schema: &Node<'a>) -> Value {
        let mut bundle = Map::new();
        let mut copied = HashSet::new();
        let mut pending = vec![schema.pointer.clone()];
        while let Some(pointer) = pending.pop() {
            let Some(part) = self.0.pointer(&pointer) else {
                continue;
            };
            if copied.insert(pointer.clone()) {
                self.copy_part(&pointer, &mut bundle);
                pending.extend(local_references(part));
            }
        }
        let reference = Value::String(local_reference(&schema.pointer));
        bundle.insert("$ref".to_string(), reference);
        Value::Object(bundle)
    }

    /// Copy the value at `pointer` to the same place in `bundle`. An array on the way is copied as a whole.
    fn copy_part(self, pointer: &str, bundle: &mut Map<String, Value>) {
        let mut source = self.0;
        let mut target = bundle;
        let mut segments = pointer.split('/').skip(1).map(decode_pointer_segment).peekable();
        while let Some(segment) = segments.next() {
            let Some(value) = source.get(&segment) else {
                return;
            };
            if segments.peek().is_none() || !value.is_object() {
                target.insert(segment, value.clone());
                return;
            }
            source = value;
            let copy = target.entry(segment).or_insert_with(|| Value::Object(Map::new()));
            let Value::Object(members) = copy else {
                return;
            };
            target = members;
        }
    }
}

/// The JSON Pointer of a reference inside the document. `None` for a reference to another one.
fn local_pointer(reference: &str) -> Option<String> {
    let pointer = urlencoding::decode(reference.strip_prefix('#')?).ok()?;
    (pointer.is_empty() || pointer.starts_with('/')).then(|| pointer.into_owned())
}

/// The reference to a JSON Pointer.
fn local_reference(pointer: &str) -> String {
    let segments: Vec<_> = pointer.split('/').map(urlencoding::encode).collect();
    format!("#{}", segments.join("/"))
}

/// The pointers of all references in `schema` that stay inside the document.
fn local_references(schema: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![schema];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(members) => {
                found.extend(members.get("$ref").and_then(Value::as_str).and_then(local_pointer));
                pending.extend(members.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_reference_and_its_pointer_are_the_same_place() {
        for (reference, pointer) in [
            (
                "#/channels/orders~1new/messages/New",
                "/channels/orders~1new/messages/New",
            ),
            (
                "#/channels/~1chat~1%7Broom%7D/messages/A%20B",
                "/channels/~1chat~1{room}/messages/A B",
            ),
        ] {
            assert_eq!(local_pointer(reference).as_deref(), Some(pointer));
            assert_eq!(local_reference(pointer), reference);
        }
        for elsewhere in ["https://example.com/schema.json#/a", "other.json", "#anchor"] {
            assert_eq!(local_pointer(elsewhere), None, "{elsewhere}");
        }
    }

    #[test]
    fn a_cycle_of_references_ends_with_an_error() {
        let document = json!({"channels": {"a": {"$ref": "#/channels/b"}, "b": {"$ref": "#/channels/a"}}});

        let result = Document::new(&document).channel("a").map(|channel| channel.key());

        assert!(
            matches!(result, Err(AsyncApiError::UnresolvedReference(_))),
            "{result:?}"
        );
    }

    #[test]
    fn a_bundle_holds_only_what_the_schema_needs() {
        let document = json!({
            "info": {"title": "Shop"},
            "components": {
                "schemas": {
                    "Order": {"properties": {"buyer": {"$ref": "#/components/schemas/User/properties/id"}}},
                    "User": {"properties": {"id": {"type": "string"}, "name": {"type": "string"}}},
                    "Unrelated": {"type": "object"}
                }
            }
        });
        let document = Document::new(&document);
        let order = document
            .target("#/components/schemas/Order")
            .expect("the schema exists");

        assert_eq!(
            document.bundle(&order),
            json!({
                "$ref": "#/components/schemas/Order",
                "components": {
                    "schemas": {
                        "Order": {"properties": {"buyer": {"$ref": "#/components/schemas/User/properties/id"}}},
                        "User": {"properties": {"id": {"type": "string"}}}
                    }
                }
            })
        );
    }
}
