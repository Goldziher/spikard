//! `AsyncAPI` v3 specification parsing and extraction.
//!
//! This module handles parsing `AsyncAPI` v3 specs and extracting structured data
//! for code generation, including channels, messages, operations, and metadata.

use anyhow::{Context, Result};
use asyncapiv3::spec::{AsyncApiSpec, AsyncApiV3Spec};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

/// The entries of a map of the spec, in the order of their names.
///
/// `asyncapiv3` parses every map into a `HashMap`, whose order changes from one run to the next.
pub(super) fn sorted<V>(map: &asyncapiv3::spec::Map<String, V>) -> BTreeMap<&String, &V> {
    map.iter().collect()
}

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

/// Channel operation metadata from `AsyncAPI` spec
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ChannelOperation {
    pub name: String,
    pub action: String,
    pub messages: Vec<String>,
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

    let spec: AsyncApiSpec = if path.extension().and_then(OsStr::to_str) == Some("json") {
        serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse AsyncAPI JSON from {}", path.display()))?
    } else {
        serde_saphyr::from_str(&content)
            .with_context(|| format!("Failed to parse AsyncAPI YAML from {}", path.display()))?
    };

    match spec {
        AsyncApiSpec::V3_0_0(v3_spec) => Ok(v3_spec),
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

    for (message_name, message_ref_or) in sorted(&spec.components.messages) {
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

    for (channel_name, channel_ref_or) in sorted(&spec.channels) {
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

    for (msg_name, msg_ref_or) in sorted(&channel.messages) {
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
            examples.push(sorted_payload_to_value(&example.payload)?);
        }
    }

    if examples.is_empty() {
        examples = generate_example_from_schema(&schema)?;
    }

    Ok(Some(MessageDefinition { schema, examples }))
}

/// Convert an `AsyncAPI` message example payload to a JSON object with deterministic key order.
///
/// `asyncapiv3::spec::message::MessageExample::payload` is a `HashMap<String, serde_json::Value>`,
/// so its iteration order is randomized per process and does not reflect the source document's
/// key order. Sorting keys before building the JSON object keeps generated fixtures byte-identical
/// across runs regardless of the upstream `HashMap`'s iteration order.
fn sorted_payload_to_value(payload: &HashMap<String, Value>) -> Result<Value> {
    let mut keys: Vec<&String> = payload.keys().collect();
    keys.sort();

    let mut object = serde_json::Map::with_capacity(payload.len());
    for key in keys {
        let value = payload
            .get(key)
            .cloned()
            .context("AsyncAPI message example payload key vanished during sort")?;
        object.insert(key.clone(), value);
    }

    Ok(Value::Object(object))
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

/// Determine primary protocol from `AsyncAPI` spec
///
/// # Errors
///
/// Returns an error if the schema is not valid or no protocol can be determined.
pub fn detect_primary_protocol(spec: &AsyncApiV3Spec) -> Result<Protocol> {
    use asyncapiv3::spec::common::Either;
    use asyncapiv3::spec::server::Server;

    let spec_doc =
        serde_json::to_value(spec).context("Failed to serialize AsyncAPI spec for server $ref resolution")?;

    for server_or_ref in sorted(&spec.servers).into_values() {
        match server_or_ref {
            Either::Right(server) => {
                let protocol = Protocol::from_protocol_string(&server.protocol);
                tracing::debug!("Detected protocol: {:?} from '{}'", protocol, server.protocol);
                return Ok(protocol);
            }
            Either::Left(reference) => {
                if let Some(server) = resolve_ref_as::<Server>(&spec_doc, &reference.reference) {
                    let protocol = Protocol::from_protocol_string(&server.protocol);
                    tracing::debug!(
                        "Detected protocol: {:?} from referenced '{}'",
                        protocol,
                        server.protocol
                    );
                    return Ok(protocol);
                }
                tracing::debug!("Skipping unresolved server reference: {}", reference.reference);
            }
        }
    }

    tracing::warn!("Could not determine protocol from spec, defaulting to WebSocket");
    Ok(Protocol::WebSocket)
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

/// Resolve channel reference to channel path
#[must_use]
pub fn resolve_channel_from_ref(reference: &str) -> Option<String> {
    let raw = reference.strip_prefix("#/channels/")?;
    let decoded = raw.split('/').map(decode_pointer_segment).collect::<Vec<_>>().join("/");
    let normalized = decoded.trim_start_matches('/').to_string();
    Some(format!("/{normalized}"))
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
pub fn collect_message_channels(spec: &AsyncApiV3Spec) -> (HashMap<String, String>, HashMap<String, String>) {
    use asyncapiv3::spec::common::Either;

    let mut map = HashMap::new();
    let mut aliases = HashMap::new();

    for (channel_path, channel_ref_or) in sorted(&spec.channels) {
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
            for (message_name, message_ref) in sorted(&channel.messages) {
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
    aliases: &HashMap<String, String>,
) -> HashMap<String, Vec<MessageOperationMetadata>> {
    use asyncapiv3::spec::common::Either;

    let mut map: HashMap<String, Vec<MessageOperationMetadata>> = HashMap::new();

    for (op_name, operation_ref) in sorted(&spec.operations) {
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

/// Collect channel operations from spec
#[must_use]
pub fn collect_channel_operations(spec: &AsyncApiV3Spec) -> HashMap<String, Vec<ChannelOperation>> {
    use asyncapiv3::spec::common::Either;

    let mut map: HashMap<String, Vec<ChannelOperation>> = HashMap::new();

    for (op_name, operation_ref) in sorted(&spec.operations) {
        let operation = match operation_ref {
            Either::Right(op) => op,
            Either::Left(_) => continue,
        };

        let Some(channel_path) = resolve_channel_from_ref(&operation.channel.reference) else {
            continue;
        };

        let messages = operation.messages.as_ref().map_or_default(|refs| {
            refs.iter()
                .filter_map(|reference| resolve_message_from_ref(&reference.reference))
                .collect::<Vec<_>>()
        });

        let replies = if let Some(Either::Right(reply)) = &operation.reply {
            reply
                .messages
                .iter()
                .filter_map(|reference| resolve_message_from_ref(&reference.reference))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };

        map.entry(channel_path).or_default().push(ChannelOperation {
            name: op_name.clone(),
            action: operation_action_name(&operation.action).to_string(),
            messages,
            replies,
        });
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
}
