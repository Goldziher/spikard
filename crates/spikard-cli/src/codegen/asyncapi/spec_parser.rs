//! `AsyncAPI` v3 specification parsing and extraction.
//!
//! The fixtures and the validation use it. Code is generated from the document that the front end of
//! `spikard-codegen` reads.

use anyhow::{Context, Result, bail};
use asyncapiv3::spec::{AsyncApiSpec, AsyncApiV3Spec};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

/// Message definition with schema and examples
#[derive(Debug, Clone)]
pub struct MessageDefinition {
    pub schema: Value,
    pub examples: Vec<Value>,
}

/// Message operation metadata from `AsyncAPI` spec
#[derive(Debug, Clone)]
pub struct MessageOperationMetadata {
    pub name: String,
    pub action: String,
    pub replies: Vec<String>,
}

/// Parse an `AsyncAPI` v3 specification file
///
/// Supports both JSON and YAML formats
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_asyncapi_schema(path: &Path) -> Result<AsyncApiV3Spec> {
    let content =
        fs::read_to_string(path).with_context(|| format!("Failed to read AsyncAPI file: {}", path.display()))?;

    let mut document: Value = if path.extension().and_then(OsStr::to_str) == Some("json") {
        serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse AsyncAPI JSON from {}", path.display()))?
    } else {
        serde_saphyr::from_str(&content)
            .with_context(|| format!("Failed to parse AsyncAPI YAML from {}", path.display()))?
    };

    wrap_example_values(&mut document);
    let AsyncApiSpec::V3_0_0(spec) = serde_json::from_value(document)
        .with_context(|| format!("Failed to read the AsyncAPI document {}", path.display()))?;
    Ok(spec)
}

/// The member that holds the payload of an example that is not an object.
const EXAMPLE_VALUE: &str = "x-spikard-example-value";

/// Puts each example payload that is not an object into one.
///
/// The payload of an `AsyncAPI` example is any JSON value, but `asyncapiv3` rejects a document with
/// an example that is not an object. [`example_payload`] is the reverse.
fn wrap_example_values(document: &mut Value) {
    let mut messages = Vec::new();
    messages_mut(document, &mut messages);
    for message in messages {
        let Some(examples) = message.get_mut("examples").and_then(Value::as_array_mut) else {
            continue;
        };
        for payload in examples.iter_mut().filter_map(|example| example.get_mut("payload")) {
            if !payload.is_object() {
                *payload = json!({ EXAMPLE_VALUE: payload.take() });
            }
        }
    }
}

/// The messages and message traits that `holder`, a document, a channel or its components, defines.
fn messages_mut<'a>(holder: &'a mut Value, messages: &mut Vec<&'a mut Value>) {
    for (key, value) in holder.as_object_mut().into_iter().flatten() {
        match key.as_str() {
            "messages" | "messageTraits" => {
                messages.extend(value.as_object_mut().into_iter().flat_map(Map::values_mut));
            }
            "channels" => {
                for channel in value.as_object_mut().into_iter().flat_map(Map::values_mut) {
                    messages_mut(channel, messages);
                }
            }
            "components" => messages_mut(value, messages),
            _ => {}
        }
    }
}

/// Extract message schemas from `AsyncAPI` spec for fixture generation
///
/// Returns a map of message name -> JSON Schema for generating test fixtures
///
/// # Errors
///
/// Returns an error if a referenced message or schema cannot be resolved.
pub fn extract_message_schemas(spec: &AsyncApiV3Spec) -> Result<BTreeMap<String, MessageDefinition>> {
    use asyncapiv3::spec::common::Either;
    use asyncapiv3::spec::{channel::Channel, message::Message};

    let mut schemas = BTreeMap::new();
    let spec_doc = serde_json::to_value(spec).context("Failed to serialize AsyncAPI spec for $ref resolution")?;

    for (message_name, message_ref_or) in by_name(&spec.components.messages) {
        tracing::debug!("Processing message: {}", message_name);

        match message_ref_or {
            Either::Right(message) => {
                if let Some(definition) = build_message_definition(message, message_name, &spec_doc)? {
                    schemas.insert(message_name.clone(), definition);
                }
            }
            Either::Left(reference) => {
                if let Some(message) = resolve_ref_as::<Message>(&spec_doc, &reference.reference) {
                    if let Some(definition) = build_message_definition(&message, message_name, &spec_doc)? {
                        schemas.insert(message_name.clone(), definition);
                    }
                } else {
                    tracing::debug!(
                        "Skipping unresolved message reference: {} -> {}",
                        message_name,
                        reference.reference
                    );
                }
            }
        }
    }

    for (channel_name, channel_ref_or) in by_name(&spec.channels) {
        tracing::debug!("Processing channel: {}", channel_name);

        match channel_ref_or {
            Either::Right(channel) => {
                process_channel_messages(channel_name, channel, &spec_doc, &mut schemas)?;
            }
            Either::Left(reference) => {
                if let Some(channel) = resolve_ref_as::<Channel>(&spec_doc, &reference.reference) {
                    process_channel_messages(channel_name, &channel, &spec_doc, &mut schemas)?;
                } else {
                    tracing::debug!("Skipping unresolved channel reference: {}", reference.reference);
                }
            }
        }
    }

    Ok(schemas)
}

fn process_channel_messages(
    channel_name: &str,
    channel: &asyncapiv3::spec::channel::Channel,
    spec_doc: &Value,
    schemas: &mut BTreeMap<String, MessageDefinition>,
) -> Result<()> {
    use asyncapiv3::spec::common::Either;
    use asyncapiv3::spec::message::Message;

    for (msg_name, msg_ref_or) in by_name(&channel.messages) {
        let full_name = format!("{}_{}", channel_name.trim_start_matches('/'), msg_name);
        match msg_ref_or {
            Either::Right(message) => {
                if let Some(definition) = build_message_definition(message, &full_name, spec_doc)? {
                    schemas.insert(full_name, definition);
                }
            }
            Either::Left(reference) => {
                if let Some(message) = resolve_ref_as::<Message>(spec_doc, &reference.reference) {
                    if let Some(definition) = build_message_definition(&message, &full_name, spec_doc)? {
                        schemas.insert(full_name, definition);
                    }
                } else {
                    tracing::debug!(
                        "Channel {} message {} unresolved reference: {}",
                        channel_name,
                        msg_name,
                        reference.reference
                    );
                }
            }
        }
    }

    Ok(())
}

/// The entries of a map of the document in the order of their names.
///
/// `asyncapiv3` parses every map of the document into a `HashMap`, whose order differs between
/// two runs, so every loop that affects generated files goes through this function.
fn by_name<T>(map: &HashMap<String, T>) -> BTreeMap<&String, &T> {
    map.iter().collect()
}

fn example_payload(payload: &HashMap<String, Value>) -> Value {
    if let Some(value) = payload.get(EXAMPLE_VALUE) {
        return value.clone();
    }
    Value::Object(
        payload
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

fn build_message_definition(
    message: &asyncapiv3::spec::message::Message,
    message_name: &str,
    spec_doc: &Value,
) -> Result<Option<MessageDefinition>> {
    let Some(schema) = extract_schema_from_message(message, message_name, spec_doc)? else {
        return Ok(None);
    };
    let schema = resolve_schema_tree(spec_doc, &schema, 32);

    let mut examples: Vec<Value> = Vec::new();
    for example in &message.examples {
        if !example.payload.is_empty() {
            examples.push(example_payload(&example.payload));
        }
    }

    if examples.is_empty() {
        examples = generate_example_from_schema(&schema)?;
    }

    Ok(Some(MessageDefinition { schema, examples }))
}

/// Extract JSON Schema from an `AsyncAPI` Message object
fn extract_schema_from_message(
    message: &asyncapiv3::spec::message::Message,
    message_name: &str,
    spec_doc: &Value,
) -> Result<Option<Value>> {
    use asyncapiv3::spec::common::Either;

    let Some(payload) = &message.payload else {
        tracing::debug!("Message {} has no payload", message_name);
        return Ok(None);
    };

    match payload {
        Either::Right(schema_or_multiformat) => match schema_or_multiformat {
            Either::Left(schema) => {
                let schema_json =
                    serde_json::to_value(schema).context("Failed to serialize schemars::Schema to JSON")?;
                Ok(Some(schema_json))
            }
            Either::Right(multi_format) => Ok(Some(multi_format.schema.clone())),
        },
        Either::Left(reference) => {
            if let Some(resolved) = resolve_ref_value(spec_doc, &reference.reference) {
                Ok(Some(normalize_schema_ref_value(resolved)))
            } else {
                tracing::debug!(
                    "Message {} payload has unresolved reference: {}",
                    message_name,
                    reference.reference
                );
                Ok(None)
            }
        }
    }
}

/// Generate example data from JSON Schema
///
/// Creates a simple valid example based on the schema properties
///
/// # Errors
///
/// Returns an error if the generator does not support a construct of the schema.
pub fn generate_example_from_schema(schema: &Value) -> Result<Vec<Value>> {
    let mut examples = Vec::new();

    if let Some(schema_examples) = schema.get("examples").and_then(Value::as_array) {
        examples.extend(schema_examples.clone());
    }

    if examples.is_empty()
        && schema
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|ty| ty.eq_ignore_ascii_case("array"))
    {
        if let Some(items) = schema.get("items") {
            let generated = generate_example_from_schema(items)?;
            let template = generated
                .into_iter()
                .next()
                .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
            let min_items = schema.get("minItems").and_then(serde_json::Value::as_u64).unwrap_or(1);
            let mut target_len = usize::try_from(min_items).unwrap_or(usize::MAX);
            if target_len == 0 {
                target_len = 1;
            }
            let capped_len = target_len.min(5);
            let mut array_values = Vec::new();
            for _ in 0..capped_len {
                array_values.push(template.clone());
            }
            examples.push(Value::Array(array_values));
        } else {
            examples.push(Value::Array(vec![]));
        }
    }

    if examples.is_empty()
        && let Some(obj) = schema.get("properties").and_then(Value::as_object)
    {
        let mut example = serde_json::Map::new();

        for (prop_name, prop_schema) in obj {
            let example_value = if let Some(const_val) = prop_schema.get("const") {
                const_val.clone()
            } else if let Some(type_str) = prop_schema.get("type").and_then(Value::as_str) {
                match type_str {
                    "string" => {
                        if let Some(format) = prop_schema.get("format").and_then(Value::as_str) {
                            match format {
                                "date-time" => Value::String("2024-01-15T10:30:00Z".to_string()),
                                "date" => Value::String("2024-01-15".to_string()),
                                "time" => Value::String("10:30:00".to_string()),
                                "email" => Value::String("user@example.com".to_string()),
                                "uri" => Value::String("https://example.com".to_string()),
                                "uuid" => Value::String("550e8400-e29b-41d4-a716-446655440000".to_string()),
                                _ => Value::String(format!("example_{prop_name}")),
                            }
                        } else {
                            Value::String(format!("example_{prop_name}"))
                        }
                    }
                    "number" => Value::Number(
                        serde_json::Number::from_f64(std::f64::consts::PI)
                            .unwrap_or_else(|| serde_json::Number::from(314)),
                    ),
                    "integer" => Value::Number(serde_json::Number::from(42)),
                    "boolean" => Value::Bool(true),
                    _ => Value::Null,
                }
            } else {
                Value::Null
            };

            example.insert(prop_name.clone(), example_value);
        }

        examples.push(Value::Object(example));
    }

    if examples.is_empty() {
        examples.push(Value::Object(serde_json::Map::new()));
    }

    Ok(examples)
}

/// Protocol types supported by `AsyncAPI`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    WebSocket,
    Sse,
    Http,
    Kafka,
    Mqtt,
    Amqp,
    Other,
}

impl Protocol {
    /// Detect protocol from `AsyncAPI` server definition
    #[must_use]
    pub fn from_protocol_string(protocol: &str) -> Self {
        match protocol.to_lowercase().as_str() {
            "ws" | "wss" | "websocket" | "websockets" => Self::WebSocket,
            "sse" | "server-sent-events" => Self::Sse,
            "http" | "https" => Self::Http,
            "kafka" => Self::Kafka,
            "mqtt" => Self::Mqtt,
            "amqp" => Self::Amqp,
            _ => Self::Other,
        }
    }

    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::WebSocket => "websocket",
            Self::Sse => "sse",
            Self::Http => "http",
            Self::Kafka => "kafka",
            Self::Mqtt => "mqtt",
            Self::Amqp => "amqp",
            Self::Other => "other",
        }
    }
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// The protocol of the first server, by name, of an `AsyncAPI` document.
///
/// # Errors
///
/// Returns an error if a server has an unknown protocol, or if no server declares one: nothing says
/// then how the channels are served. The error names a channel and the protocol.
pub fn detect_primary_protocol(spec: &AsyncApiV3Spec) -> Result<Protocol> {
    use asyncapiv3::spec::common::Either;
    use asyncapiv3::spec::server::Server;

    let spec_doc =
        serde_json::to_value(spec).context("Failed to serialize AsyncAPI spec for server $ref resolution")?;

    let mut primary = None;
    for (name, server_or_ref) in by_name(&spec.servers) {
        let declared = match server_or_ref {
            Either::Right(server) => server.protocol.clone(),
            Either::Left(reference) => {
                resolve_ref_as::<Server>(&spec_doc, &reference.reference)
                    .with_context(|| format!("server `{name}` has an unresolved reference `{}`", reference.reference))?
                    .protocol
            }
        };
        let protocol = Protocol::from_protocol_string(&declared);
        if protocol == Protocol::Other {
            // It does not matter when no channel is on the server.
            if let Some(channel) = channel_on_server(spec, name) {
                bail!("channel `{channel}` uses the unknown protocol `{declared}` of server `{name}`");
            }
            continue;
        }
        primary.get_or_insert(protocol);
    }

    primary.with_context(|| {
        by_name(&spec.channels).keys().next().map_or_else(
            || "no server declares a protocol".to_string(),
            |channel| format!("the protocol of channel `{channel}` is unknown, because no server declares one"),
        )
    })
}

/// The first channel, by name, that is offered on `server`: it names that server or no server at all.
fn channel_on_server<'a>(spec: &'a AsyncApiV3Spec, server: &str) -> Option<&'a str> {
    use asyncapiv3::spec::common::Either;

    let reference = format!("#/servers/{}", server.replace('~', "~0").replace('/', "~1"));
    by_name(&spec.channels)
        .into_iter()
        .find(|(_, channel)| match channel {
            Either::Right(channel) => {
                channel.servers.is_empty() || channel.servers.iter().any(|named| named.reference == reference)
            }
            // The servers of a referenced channel are not read here.
            Either::Left(_) => true,
        })
        .map(|(name, _)| name.as_str())
}

/// Decode JSON pointer segments
#[must_use]
pub fn decode_pointer_segment(segment: &str) -> String {
    segment.replace("~1", "/").replace("~0", "~")
}

fn reference_to_pointer(reference: &str) -> Option<String> {
    let raw = reference.strip_prefix("#/")?;
    let mut pointer = String::new();
    for segment in raw.split('/') {
        pointer.push('/');
        pointer.push_str(&decode_pointer_segment(segment));
    }
    Some(pointer)
}

fn resolve_ref_value(document: &Value, reference: &str) -> Option<Value> {
    let mut current = reference.to_string();
    let mut visited = HashSet::new();

    for _ in 0..32 {
        if !visited.insert(current.clone()) {
            return None;
        }

        let pointer = reference_to_pointer(&current)?;
        let value = document.pointer(&pointer)?;

        if let Some(next_ref) = value.get("$ref").and_then(Value::as_str) {
            current = next_ref.to_string();
            continue;
        }

        return Some(value.clone());
    }

    None
}

fn resolve_ref_as<T>(document: &Value, reference: &str) -> Option<T>
where
    T: serde::de::DeserializeOwned,
{
    let value = resolve_ref_value(document, reference)?;
    serde_json::from_value(value).ok()
}

fn normalize_schema_ref_value(value: Value) -> Value {
    if let Some(obj) = value.as_object()
        && obj.get("schemaFormat").is_some()
        && let Some(schema) = obj.get("schema")
    {
        return schema.clone();
    }
    value
}

fn resolve_schema_tree(document: &Value, schema: &Value, remaining_depth: usize) -> Value {
    if remaining_depth == 0 {
        return schema.clone();
    }

    if let Some(reference) = schema.get("$ref").and_then(Value::as_str)
        && let Some(resolved) = resolve_ref_value(document, reference)
    {
        return resolve_schema_tree(document, &normalize_schema_ref_value(resolved), remaining_depth - 1);
    }

    match schema {
        Value::Object(map) => {
            let mut resolved = serde_json::Map::new();
            for (key, value) in map {
                resolved.insert(key.clone(), resolve_schema_tree(document, value, remaining_depth - 1));
            }
            Value::Object(resolved)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| resolve_schema_tree(document, item, remaining_depth - 1))
                .collect(),
        ),
        _ => schema.clone(),
    }
}

/// Resolve message reference to message name
#[must_use]
pub fn resolve_message_from_ref(reference: &str) -> Option<String> {
    if let Some(name) = reference.strip_prefix("#/components/messages/") {
        return Some(name.to_string());
    }

    if let Some(rest) = reference.strip_prefix("#/channels/") {
        let mut parts = rest.split('/');
        let channel = parts.next()?;
        if parts.next()? != "messages" {
            return None;
        }
        let message = parts.next()?;
        let channel_name = decode_pointer_segment(channel);
        let slug = channel_name.trim_start_matches('/').replace('/', "_");
        return Some(format!("{}_{}", slug, decode_pointer_segment(message)));
    }

    None
}

/// Get operation action name as string
#[must_use]
pub const fn operation_action_name(action: &asyncapiv3::spec::operation::OperationAction) -> &'static str {
    use asyncapiv3::spec::operation::OperationAction;
    match action {
        OperationAction::Send => "send",
        OperationAction::Receive => "receive",
    }
}

/// Collect message channel addresses from spec
#[must_use]
pub fn collect_message_channels(spec: &AsyncApiV3Spec) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    use asyncapiv3::spec::common::Either;

    let mut map = BTreeMap::new();
    let mut aliases = BTreeMap::new();

    for (channel_path, channel_ref_or) in by_name(&spec.channels) {
        let address = match channel_ref_or {
            Either::Right(channel) => channel.address.clone().unwrap_or_else(|| channel_path.clone()),
            Either::Left(_) => continue,
        };
        let normalized_address = if address.starts_with('/') {
            address
        } else {
            format!("/{address}")
        };

        if let Either::Right(channel) = channel_ref_or {
            for (message_name, message_ref) in by_name(&channel.messages) {
                let slug = channel_path.trim_start_matches('/').replace('/', "_");
                let inline_key = format!("{slug}_{message_name}");
                match message_ref {
                    Either::Right(_) => {
                        map.entry(inline_key).or_insert_with(|| normalized_address.clone());
                    }
                    Either::Left(reference) => {
                        let target =
                            resolve_message_from_ref(&reference.reference).unwrap_or_else(|| message_name.clone());
                        map.entry(target.clone()).or_insert_with(|| normalized_address.clone());
                        aliases.insert(inline_key, target);
                    }
                }
            }
        }
    }

    (map, aliases)
}

/// Collect message operations from spec
#[must_use]
pub fn collect_message_operations(
    spec: &AsyncApiV3Spec,
    aliases: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<MessageOperationMetadata>> {
    use asyncapiv3::spec::common::Either;

    let mut map: BTreeMap<String, Vec<MessageOperationMetadata>> = BTreeMap::new();

    for (op_name, operation_ref) in by_name(&spec.operations) {
        let operation = match operation_ref {
            Either::Right(op) => op,
            Either::Left(_) => continue,
        };

        let replies: Vec<String> = if let Some(Either::Right(reply)) = &operation.reply {
            reply
                .messages
                .iter()
                .filter_map(|reference| resolve_message_from_ref(&reference.reference))
                .collect()
        } else {
            Vec::new()
        };

        if let Some(message_refs) = &operation.messages {
            for reference in message_refs {
                if let Some(name) = resolve_message_from_ref(&reference.reference) {
                    let resolved_name = aliases.get(&name).cloned().unwrap_or_else(|| name.clone());
                    map.entry(resolved_name).or_default().push(MessageOperationMetadata {
                        name: op_name.clone(),
                        action: operation_action_name(&operation.action).to_string(),
                        replies: replies.clone(),
                    });
                }
            }
        }
    }

    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_protocol_detection() {
        assert_eq!(Protocol::from_protocol_string("ws"), Protocol::WebSocket);
        assert_eq!(Protocol::from_protocol_string("wss"), Protocol::WebSocket);
        assert_eq!(Protocol::from_protocol_string("websocket"), Protocol::WebSocket);
        assert_eq!(Protocol::from_protocol_string("sse"), Protocol::Sse);
        assert_eq!(Protocol::from_protocol_string("server-sent-events"), Protocol::Sse);
        assert_eq!(Protocol::from_protocol_string("http"), Protocol::Http);
        assert_eq!(Protocol::from_protocol_string("https"), Protocol::Http);
        assert_eq!(Protocol::from_protocol_string("kafka"), Protocol::Kafka);
        assert_eq!(Protocol::from_protocol_string("unknown"), Protocol::Other);
    }

    #[test]
    fn test_decode_pointer_segment() {
        assert_eq!(decode_pointer_segment("hello~1world"), "hello/world");
        assert_eq!(decode_pointer_segment("test~0value"), "test~value");
    }

    #[test]
    fn test_resolve_message_from_ref_components() {
        let result = resolve_message_from_ref("#/components/messages/UserMessage");
        assert_eq!(result, Some("UserMessage".to_string()));
    }

    #[test]
    fn test_reference_to_pointer_decodes_json_pointer_segments() {
        let pointer = reference_to_pointer("#/channels/user~1signedup/messages/user~0created");
        assert_eq!(
            pointer,
            Some("/channels/user/signedup/messages/user~created".to_string())
        );
    }

    #[test]
    fn test_resolve_ref_value_follows_nested_local_refs() {
        let doc = serde_json::json!({
            "components": {
                "schemas": {
                    "A": { "$ref": "#/components/schemas/B" },
                    "B": { "type": "object", "properties": { "id": { "type": "string" } } }
                }
            }
        });

        let resolved = resolve_ref_value(&doc, "#/components/schemas/A").expect("resolved schema");
        assert_eq!(resolved["type"], "object");
        assert!(resolved["properties"].get("id").is_some());
    }

    #[test]
    fn test_detect_primary_protocol_resolves_server_refs() {
        let spec_value = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Test", "version": "1.0.0" },
            "servers": {
                "default": { "$ref": "#/components/servers/wsServer" }
            },
            "channels": {},
            "operations": {},
            "components": {
                "servers": {
                    "wsServer": {
                        "host": "example.com",
                        "protocol": "wss"
                    }
                }
            }
        });

        let spec = match serde_json::from_value::<AsyncApiSpec>(spec_value).expect("valid asyncapi spec") {
            AsyncApiSpec::V3_0_0(v3) => v3,
        };

        let protocol = detect_primary_protocol(&spec).expect("protocol detection");
        assert_eq!(protocol, Protocol::WebSocket);
    }

    #[test]
    fn an_example_payload_can_be_any_json_value() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("batch.asyncapi.json");
        let document = json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Test", "version": "1.0.0" },
            "channels": {
                "events": {
                    "address": "/events",
                    "messages": { "count": { "payload": { "type": "integer" }, "examples": [{ "payload": 3 }] } }
                }
            },
            "components": {
                "messages": {
                    "batch": {
                        "payload": { "type": "array", "items": { "type": "integer" } },
                        "examples": [{ "payload": [1, 2] }]
                    },
                    "event": { "payload": { "type": "object" }, "examples": [{ "payload": { "id": 7 } }] }
                }
            }
        });
        fs::write(&path, document.to_string()).expect("write document");

        let spec = parse_asyncapi_schema(&path).expect("valid document");
        let messages = extract_message_schemas(&spec).expect("messages");
        assert_eq!(messages["batch"].examples, [json!([1, 2])]);
        assert_eq!(messages["event"].examples, [json!({ "id": 7 })]);
        let count = messages.values().find(|message| message.schema["type"] == "integer");
        assert_eq!(count.expect("inline message").examples, [json!(3)]);
    }

    fn spec_with_servers(servers: Value) -> AsyncApiV3Spec {
        let AsyncApiSpec::V3_0_0(spec) = serde_json::from_value::<AsyncApiSpec>(serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Test", "version": "1.0.0" },
            "servers": servers,
            "channels": { "loft": { "address": "/loft", "messages": {} } }
        }))
        .expect("valid asyncapi spec");
        spec
    }

    #[test]
    fn an_unknown_protocol_names_the_channel_and_the_protocol() {
        let spec = spec_with_servers(serde_json::json!({
            "main": { "host": "example.com", "protocol": "carrier-pigeon" }
        }));
        let message = detect_primary_protocol(&spec)
            .expect_err("no such protocol")
            .to_string();
        assert!(message.contains("`loft`"), "{message}");
        assert!(message.contains("`carrier-pigeon`"), "{message}");
    }

    #[test]
    fn a_document_without_servers_is_not_assumed_to_use_websockets() {
        let message = detect_primary_protocol(&spec_with_servers(serde_json::json!({})))
            .expect_err("no protocol is declared")
            .to_string();
        assert!(message.contains("`loft`"), "{message}");
    }
}
