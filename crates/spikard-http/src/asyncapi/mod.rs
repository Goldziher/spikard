//! `AsyncAPI` v3 HTTP endpoints and spec parsing
//!
//! `GET /asyncapi.json` returns the registered `AsyncAPI` spec from app state.
//!
//! Two development tools work on a spec in the request body, so they have a switch of their own,
//! [`AsyncApiConfig::enable_dev_endpoints`]:
//! - `POST /asyncapi/parse` — parse a raw `AsyncAPI` 3.0 spec JSON and return structured data
//! - `POST /asyncapi/validate` — validate a message payload against a channel's message schema
//!
//! All business logic lives here. Language bindings only wire config and convert types.

mod document;
mod schemas;

pub use schemas::{AsyncApiError, ChannelSchemas};

use self::document::Document;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use spikard_core::SchemaValidator;
use std::collections::HashMap;
use std::sync::Arc;

/// `AsyncAPI` HTTP endpoint configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct AsyncApiConfig {
    /// Serve GET /asyncapi.json (default: false)
    pub enabled: bool,
    /// Pre-registered `AsyncAPI` spec to serve from GET /asyncapi.json
    pub spec: Option<serde_json::Value>,
    /// Also serve POST /asyncapi/parse and POST /asyncapi/validate (default: false)
    ///
    /// They are development tools: they parse a spec, and compile a schema, that the caller sends. They
    /// have no effect unless `enabled` is set.
    #[serde(default)]
    pub enable_dev_endpoints: bool,
}

/// State shared across `AsyncAPI` HTTP handlers
#[derive(Clone)]
pub(crate) struct AsyncApiState {
    /// Optionally pre-registered spec for GET /asyncapi.json
    pub registered_spec: Option<Arc<Value>>,
}

/// A single channel extracted from an `AsyncAPI` spec
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(
    clippy::derive_partial_eq_without_eq,
    reason = "`Eq` on a public type is a promise to keep it"
)]
pub struct ParsedChannel {
    /// Channel key from the spec (e.g. "chat/messages")
    pub name: String,
    /// Channel address / path
    pub address: String,
    /// Message names declared on this channel
    pub messages: Vec<String>,
    /// Bindings (ws / http / amqp / …) as raw JSON for forward-compatibility
    pub bindings: Option<serde_json::Value>,
}

/// A single operation extracted from an `AsyncAPI` spec
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(
    clippy::derive_partial_eq_without_eq,
    reason = "`Eq` on a public type is a promise to keep it"
)]
pub struct ParsedOperation {
    /// Operation name
    pub name: String,
    /// Operation action: "send" or "receive"
    pub action: String,
    /// Channel reference (resolved to the channel name)
    pub channel: String,
}

/// A resolved message (name + JSON Schema)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[allow(
    clippy::derive_partial_eq_without_eq,
    reason = "`Eq` on a public type is a promise to keep it"
)]
pub struct ParsedMessage {
    /// Message name
    pub name: String,
    /// Resolved JSON Schema for the message payload, if available
    pub schema: Option<serde_json::Value>,
}

/// Full parse result returned by `POST /asyncapi/parse`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParseResult {
    /// Version of the `AsyncAPI` specification that the document declares
    pub spec_version: String,
    /// Title of the API
    pub title: String,
    /// Version of the API
    pub api_version: String,
    /// Channels of the document
    pub channels: Vec<ParsedChannel>,
    /// Operations of the document
    pub operations: Vec<ParsedOperation>,
    /// Messages of the document
    pub messages: Vec<ParsedMessage>,
}

/// The document without the examples of its messages, which nothing here reads.
///
/// `asyncapiv3` rejects a document with an example payload that is not an object, but `AsyncAPI`
/// allows any JSON value.
fn without_message_examples(spec: &Value) -> Value {
    let mut document = spec.clone();
    let mut messages = Vec::new();
    messages_mut(&mut document, &mut messages);
    for message in messages {
        if let Some(message) = message.as_object_mut() {
            message.remove("examples");
        }
    }
    document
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

/// Parse an `AsyncAPI` 3.0 spec from a JSON [`Value`] and return structured data.
///
/// # Errors
///
/// Returns [`AsyncApiError::MissingVersion`], [`AsyncApiError::UnsupportedVersion`] or [`AsyncApiError::Parse`] if the
/// spec is not a valid `AsyncAPI` 3.0.0 document.
pub fn parse_asyncapi_value(spec: &Value) -> Result<ParseResult, AsyncApiError> {
    use asyncapiv3::spec::AsyncApiSpec;

    if let Some(version) = spec.get("asyncapi").and_then(Value::as_str) {
        if version != "3.0.0" {
            return Err(AsyncApiError::UnsupportedVersion(version.to_string()));
        }
    } else if spec.get("asyncapi").is_none() {
        return Err(AsyncApiError::MissingVersion);
    }

    let raw: AsyncApiSpec = serde_json::from_value(without_message_examples(spec)).map_err(AsyncApiError::Parse)?;

    let AsyncApiSpec::V3_0_0(v3) = raw;

    let spec_version = "3.0.0".to_string();

    let title = v3.info.title.clone();
    let api_version = v3.info.version.clone();

    let spec_doc = serde_json::to_value(&v3).map_err(AsyncApiError::Serialize)?;

    let channels = extract_channels(&v3, &spec_doc);
    let operations = extract_operations(&v3);
    let messages = extract_messages(&v3, &spec_doc);

    Ok(ParseResult {
        spec_version,
        title,
        api_version,
        channels,
        operations,
        messages,
    })
}

fn extract_channels(v3: &asyncapiv3::spec::AsyncApiV3Spec, spec_doc: &Value) -> Vec<ParsedChannel> {
    use asyncapiv3::spec::common::Either;

    let mut channels = Vec::new();

    for (name, channel_ref_or) in &v3.channels {
        match channel_ref_or {
            Either::Right(channel) => {
                let address = channel.address.clone().unwrap_or_else(|| name.clone());
                let messages: Vec<String> = channel.messages.keys().cloned().collect();
                // ~keep asyncapiv3 does not expose channel binding fields, so raw spec_doc preserves them.
                let bindings = spec_doc
                    .pointer(&format!("/channels/{}/bindings", name.replace('/', "~1")))
                    .cloned();
                channels.push(ParsedChannel {
                    name: name.clone(),
                    address,
                    messages,
                    bindings,
                });
            }
            Either::Left(_) => {}
        }
    }

    channels.sort_by(|a, b| a.name.cmp(&b.name));
    channels
}

fn extract_operations(v3: &asyncapiv3::spec::AsyncApiV3Spec) -> Vec<ParsedOperation> {
    use asyncapiv3::spec::common::Either;

    let mut operations = Vec::new();

    for (name, op_ref_or) in &v3.operations {
        match op_ref_or {
            Either::Right(op) => {
                use asyncapiv3::spec::operation::OperationAction;
                let action = match op.action {
                    OperationAction::Send => "send",
                    OperationAction::Receive => "receive",
                }
                .to_string();

                let channel_ref = &op.channel.reference;
                let channel = channel_ref
                    .strip_prefix("#/channels/")
                    .map_or_else(|| channel_ref.clone(), |s| s.split('/').next().unwrap_or(s).to_string());

                operations.push(ParsedOperation {
                    name: name.clone(),
                    action,
                    channel,
                });
            }
            Either::Left(_) => {}
        }
    }

    operations.sort_by(|a, b| a.name.cmp(&b.name));
    operations
}

fn extract_messages(v3: &asyncapiv3::spec::AsyncApiV3Spec, spec_doc: &Value) -> Vec<ParsedMessage> {
    use asyncapiv3::spec::common::Either;
    use asyncapiv3::spec::message::Message;

    let mut messages: HashMap<String, Option<Value>> = HashMap::new();

    for (msg_name, msg_ref_or) in &v3.components.messages {
        match msg_ref_or {
            Either::Right(msg) => {
                let schema = extract_schema_from_message(msg, spec_doc);
                messages.insert(msg_name.clone(), schema);
            }
            Either::Left(reference) => {
                if let Some(msg) = resolve_ref_as::<Message>(spec_doc, &reference.reference) {
                    let schema = extract_schema_from_message(&msg, spec_doc);
                    messages.insert(msg_name.clone(), schema);
                }
            }
        }
    }

    for (channel_name, channel_ref_or) in &v3.channels {
        match channel_ref_or {
            Either::Right(channel) => {
                for (msg_name, msg_ref_or) in &channel.messages {
                    let slug = channel_name.trim_start_matches('/').replace('/', "_");
                    let full_name = format!("{slug}_{msg_name}");
                    match msg_ref_or {
                        Either::Right(msg) => {
                            let schema = extract_schema_from_message(msg, spec_doc);
                            messages.entry(full_name).or_insert(schema);
                        }
                        Either::Left(_) => {}
                    }
                }
            }
            Either::Left(_) => {}
        }
    }

    let mut result: Vec<ParsedMessage> = messages
        .into_iter()
        .map(|(name, schema)| ParsedMessage { name, schema })
        .collect();
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

fn extract_schema_from_message(message: &asyncapiv3::spec::message::Message, spec_doc: &Value) -> Option<Value> {
    use asyncapiv3::spec::common::Either;

    let payload = message.payload.as_ref()?;
    match payload {
        Either::Right(schema_or_multi) => match schema_or_multi {
            Either::Left(schema) => serde_json::to_value(schema).ok(),
            Either::Right(multi_format) => Some(multi_format.schema.clone()),
        },
        Either::Left(reference) => resolve_ref_value(spec_doc, &reference.reference).map(normalize_schema_ref_value),
    }
}

/// Validate a message payload against its channel/message schema.
///
/// Returns `(valid, errors)`.
///
/// # Errors
///
/// Returns [`AsyncApiError`] if the spec cannot be parsed, has no such channel or message, holds a reference
/// that points to nothing, or holds a message schema that [`SchemaValidator::new`] refuses.
pub fn validate_message(
    spec: &Value,
    channel_name: &str,
    message_name: &str,
    payload: &Value,
) -> Result<(bool, Vec<String>), AsyncApiError> {
    use asyncapiv3::spec::AsyncApiSpec;

    // The document has to be AsyncAPI 3.0.0, as for `parse_asyncapi_value`. ~keep
    let _: AsyncApiSpec = serde_json::from_value(without_message_examples(spec)).map_err(AsyncApiError::Parse)?;

    let document = Document::new(spec);
    let message = document
        .channel(channel_name)?
        .messages()
        .into_iter()
        .find(|message| message.key() == message_name)
        .ok_or_else(|| AsyncApiError::UnknownMessage {
            channel: channel_name.to_string(),
            message: message_name.to_string(),
        })?;
    let message = document.message(message)?;

    let Some(schema) = message.schema else {
        return Ok((true, Vec::new()));
    };
    let errors = SchemaValidator::new(schema)
        .map_err(|error| AsyncApiError::InvalidSchema {
            message: message.name,
            reason: error.to_string(),
        })?
        .violations(payload);

    Ok((errors.is_empty(), errors))
}

fn decode_pointer_segment(segment: &str) -> String {
    segment.replace("~1", "/").replace("~0", "~")
}

fn resolve_ref_value(document: &Value, reference: &str) -> Option<Value> {
    let document = Document::new(document);
    let target = document.target(reference).and_then(|node| document.resolve(node));
    target.ok().map(|node| node.value().clone())
}

fn resolve_ref_as<T: serde::de::DeserializeOwned>(document: &Value, reference: &str) -> Option<T> {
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

/// Request body for `POST /asyncapi/parse`
#[derive(Debug, Deserialize)]
pub struct ParseRequest {
    /// The `AsyncAPI` document
    #[serde(flatten)]
    pub spec: serde_json::Value,
}

/// Response body for `POST /asyncapi/validate`
#[derive(Debug, Serialize)]
pub struct ValidationResponse {
    /// Whether the payload matches the schema of the message
    pub valid: bool,
    /// Why the payload does not match
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

/// Request body for `POST /asyncapi/validate`
#[derive(Debug, Deserialize)]
pub struct ValidateRequest {
    /// The `AsyncAPI` document
    pub spec: serde_json::Value,
    /// Name of the channel
    pub channel: String,
    /// Name of the message
    pub message: String,
    /// The payload to check
    pub payload: serde_json::Value,
}

/// `POST /asyncapi/parse`
///
/// Accepts a raw `AsyncAPI` 3.0 spec JSON body, returns structured parse result.
pub(crate) async fn handle_asyncapi_parse(
    body: Result<axum::extract::Json<Value>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let axum::extract::Json(body) = match body {
        Ok(body) => body,
        Err(rejection) => return json_rejection_response(&rejection),
    };
    match parse_asyncapi_value(&body) {
        Ok(result) => (StatusCode::OK, axum::Json(result)).into_response(),
        Err(error) => problem_response(StatusCode::BAD_REQUEST, &error.to_string()),
    }
}

/// `POST /asyncapi/validate`
///
/// Validates a message payload against the declared channel schema.
pub(crate) async fn handle_asyncapi_validate(
    body: Result<axum::extract::Json<ValidateRequest>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let axum::extract::Json(body) = match body {
        Ok(body) => body,
        Err(rejection) => return json_rejection_response(&rejection),
    };
    match validate_message(&body.spec, &body.channel, &body.message, &body.payload) {
        Ok((valid, errors)) => (StatusCode::OK, axum::Json(ValidationResponse { valid, errors })).into_response(),
        Err(error) => problem_response(StatusCode::BAD_REQUEST, &error.to_string()),
    }
}

/// `GET /asyncapi.json`
///
/// Returns the spec registered via [`AsyncApiConfig::spec`].
/// Returns 404 `ProblemDetails` if no spec is registered.
pub(crate) async fn handle_asyncapi_json(State(state): State<AsyncApiState>) -> Response {
    state.registered_spec.as_ref().map_or_else(
        || {
            problem_response(
                StatusCode::NOT_FOUND,
                "No AsyncAPI spec registered. Configure ServerConfig::asyncapi.spec to register one.",
            )
        },
        |spec| (StatusCode::OK, axum::Json((**spec).clone())).into_response(),
    )
}

/// Render a body that the JSON extractor rejects; the detail is the text of axum, for example the parse error.
fn json_rejection_response(rejection: &axum::extract::rejection::JsonRejection) -> Response {
    problem_response(rejection.status(), &rejection.body_text())
}

/// The problem of a client error, with the registered code that is closest to the status.
fn problem_response(status: StatusCode, detail: &str) -> Response {
    crate::Error::from(crate::Error::HandlerStatus(status).to_problem().with_detail(detail)).into_axum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat_api_spec() -> Value {
        serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Chat API", "version": "1.0.0" },
            "channels": {
                "chat": {
                    "address": "/chat",
                    "messages": {
                        "ChatMessage": {
                            "payload": {
                                "type": "object",
                                "properties": {
                                    "text": { "type": "string" },
                                    "user_id": { "type": "string" }
                                },
                                "required": ["text", "user_id"]
                            }
                        }
                    }
                }
            },
            "operations": {
                "sendChat": {
                    "action": "send",
                    "channel": { "$ref": "#/channels/chat" }
                }
            },
            "components": {}
        })
    }

    #[test]
    fn an_example_payload_can_be_any_json_value() {
        let mut spec = chat_api_spec();
        spec["channels"]["chat"]["messages"]["ChatMessage"]["examples"] = serde_json::json!([{ "payload": [1, 2] }]);
        let result = parse_asyncapi_value(&spec).expect("valid spec should parse");
        assert_eq!(result.messages.len(), 1);
    }

    #[test]
    fn test_parse_valid_spec_returns_structured_result() {
        let spec = chat_api_spec();
        let result = parse_asyncapi_value(&spec).expect("valid spec should parse");
        assert_eq!(result.spec_version, "3.0.0");
        assert_eq!(result.title, "Chat API");
        assert_eq!(result.api_version, "1.0.0");
        assert_eq!(result.channels.len(), 1);
        assert_eq!(result.channels[0].name, "chat");
        assert_eq!(result.operations.len(), 1);
        assert_eq!(result.operations[0].name, "sendChat");
        assert_eq!(result.operations[0].action, "send");
    }

    #[test]
    fn test_parse_invalid_version_returns_error() {
        let spec = serde_json::json!({
            "asyncapi": "2.0.0",
            "info": { "title": "Old API", "version": "1.0.0" },
            "channels": {}
        });
        let err = parse_asyncapi_value(&spec).expect_err("should fail for 2.0.0");
        assert!(
            matches!(&err, AsyncApiError::UnsupportedVersion(version) if version == "2.0.0"),
            "Unexpected error: {err}"
        );
    }

    #[test]
    fn test_parse_missing_required_field_returns_error() {
        let spec = serde_json::json!({
            "info": { "title": "No version field", "version": "1.0.0" },
            "channels": {}
        });
        let result = parse_asyncapi_value(&spec);
        assert!(
            matches!(result, Err(AsyncApiError::MissingVersion)),
            "should fail when asyncapi field is missing"
        );
    }

    #[test]
    fn test_validate_message_valid_payload() {
        let spec = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Order API", "version": "1.0.0" },
            "channels": {
                "orders/new": {
                    "address": "orders/new",
                    "messages": {
                        "NewOrder": {
                            "payload": {
                                "type": "object",
                                "properties": {
                                    "order_id": { "type": "string" },
                                    "amount": { "type": "number" },
                                    "currency": { "type": "string" }
                                },
                                "required": ["order_id", "amount", "currency"]
                            }
                        }
                    }
                }
            },
            "operations": {},
            "components": {}
        });
        let payload = serde_json::json!({
            "order_id": "ORD-001",
            "amount": 99.99,
            "currency": "USD"
        });
        let (valid, errors) = validate_message(&spec, "orders/new", "NewOrder", &payload).expect("validate");
        assert!(valid, "Expected valid, but got errors: {errors:?}");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_message_missing_required_fields() {
        let spec = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Order API", "version": "1.0.0" },
            "channels": {
                "orders/new": {
                    "address": "orders/new",
                    "messages": {
                        "NewOrder": {
                            "payload": {
                                "type": "object",
                                "properties": {
                                    "order_id": { "type": "string" },
                                    "amount": { "type": "number" },
                                    "currency": { "type": "string" }
                                },
                                "required": ["order_id", "amount", "currency"]
                            }
                        }
                    }
                }
            },
            "operations": {},
            "components": {}
        });
        let payload = serde_json::json!({ "order_id": "ORD-002" });
        let (valid, errors) = validate_message(&spec, "orders/new", "NewOrder", &payload).expect("validate");
        assert!(!valid, "Expected invalid");
        assert!(!errors.is_empty(), "Expected validation errors");
    }

    #[test]
    fn test_validate_message_unknown_channel_returns_error() {
        let spec = chat_api_spec();
        let payload = serde_json::json!({ "text": "hello", "user_id": "u1" });
        let result = validate_message(&spec, "nonexistent_channel", "ChatMessage", &payload);
        assert!(
            matches!(result, Err(AsyncApiError::UnknownChannel(name)) if name == "nonexistent_channel"),
            "Should error for unknown channel"
        );
    }

    #[test]
    fn test_parse_channel_extraction_fixture_asyncapi_channel_extraction() {
        let spec = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Chat API", "version": "1.0.0" },
            "channels": {
                "chat/messages": {
                    "address": "chat/messages",
                    "messages": {
                        "ChatMessage": { "$ref": "#/components/messages/ChatMessage" }
                    }
                },
                "user/events": {
                    "address": "user/events",
                    "messages": {
                        "UserEvent": { "$ref": "#/components/messages/UserEvent" }
                    }
                }
            },
            "operations": {},
            "components": {
                "messages": {
                    "ChatMessage": {
                        "payload": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string" },
                                "user_id": { "type": "string" }
                            },
                            "required": ["text", "user_id"]
                        }
                    },
                    "UserEvent": {
                        "payload": {
                            "type": "object",
                            "properties": {
                                "event": { "type": "string" },
                                "user_id": { "type": "string" }
                            },
                            "required": ["event", "user_id"]
                        }
                    }
                }
            }
        });
        let result = parse_asyncapi_value(&spec).expect("should parse");
        assert_eq!(result.channels.len(), 2);
        let names: Vec<&str> = result.channels.iter().map(|c| c.name.as_str()).collect();
        assert!(names.contains(&"chat/messages"), "Missing chat/messages");
        assert!(names.contains(&"user/events"), "Missing user/events");
    }

    #[test]
    fn test_parse_operation_extraction_fixture() {
        let spec = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Notification API", "version": "2.0.0" },
            "channels": {
                "notifications": {
                    "address": "notifications",
                    "messages": {
                        "Notification": { "$ref": "#/components/messages/Notification" }
                    }
                }
            },
            "operations": {
                "receiveNotification": {
                    "action": "receive",
                    "channel": { "$ref": "#/channels/notifications" },
                    "messages": [{ "$ref": "#/channels/notifications/messages/Notification" }]
                },
                "sendAck": {
                    "action": "send",
                    "channel": { "$ref": "#/channels/notifications" }
                }
            },
            "components": {
                "messages": {
                    "Notification": {
                        "payload": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "body": { "type": "string" }
                            },
                            "required": ["id", "body"]
                        }
                    }
                }
            }
        });
        let result = parse_asyncapi_value(&spec).expect("should parse");
        assert_eq!(result.channels.len(), 1);
        assert_eq!(result.operations.len(), 2);
        let op_names: Vec<&str> = result.operations.iter().map(|o| o.name.as_str()).collect();
        assert!(op_names.contains(&"receiveNotification"));
        assert!(op_names.contains(&"sendAck"));
    }

    #[test]
    fn test_parse_validate_summary_fields_fixture() {
        let spec = serde_json::json!({
            "asyncapi": "3.0.0",
            "info": {
                "title": "Inventory Service",
                "version": "3.2.1"
            },
            "channels": {
                "inventory/updates": {
                    "address": "inventory/updates",
                    "messages": {
                        "InventoryUpdate": {
                            "payload": { "type": "object" }
                        }
                    }
                }
            },
            "operations": {},
            "components": {}
        });
        let result = parse_asyncapi_value(&spec).expect("should parse");
        assert_eq!(result.spec_version, "3.0.0");
        assert_eq!(result.title, "Inventory Service");
        assert_eq!(result.api_version, "3.2.1");
        assert_eq!(result.channels.len(), 1);
    }

    #[test]
    fn a_message_schema_can_refer_to_other_schemas() {
        let mut spec = chat_api_spec();
        spec["channels"]["chat"]["messages"]["ChatMessage"]["payload"]["properties"]["user_id"] =
            serde_json::json!({ "$ref": "#/components/schemas/UserId" });
        spec["components"] = serde_json::json!({ "schemas": { "UserId": { "type": "integer" } } });
        let validate = |user_id: Value| {
            let payload = serde_json::json!({ "text": "hello", "user_id": user_id });
            validate_message(&spec, "chat", "ChatMessage", &payload)
                .expect("the schema resolves")
                .0
        };

        assert!(validate(7.into()));
        assert!(!validate("seven".into()));
    }

    #[test]
    fn a_message_reference_to_nothing_is_an_error() {
        let mut spec = chat_api_spec();
        spec["channels"]["chat"]["messages"]["ChatMessage"] =
            serde_json::json!({ "$ref": "#/components/messages/Missing" });

        let error = validate_message(&spec, "chat", "ChatMessage", &Value::Null).expect_err("nothing to check with");

        assert!(
            matches!(&error, AsyncApiError::UnresolvedReference(reference) if reference == "#/components/messages/Missing"),
            "{error}"
        );
    }

    #[test]
    fn test_decode_pointer_segment() {
        assert_eq!(decode_pointer_segment("hello~1world"), "hello/world");
        assert_eq!(decode_pointer_segment("test~0value"), "test~value");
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
    fn a_reference_finds_a_channel_with_a_slash_in_its_name() {
        let doc = serde_json::json!({
            "channels": { "orders/new": { "messages": { "NewOrder": { "name": "order" } } } }
        });

        let resolved = resolve_ref_value(&doc, "#/channels/orders~1new/messages/NewOrder");

        assert_eq!(resolved, Some(serde_json::json!({ "name": "order" })));
    }
}
