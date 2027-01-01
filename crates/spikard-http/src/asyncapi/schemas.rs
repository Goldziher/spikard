//! The schemas that check the messages of one channel while the server runs.

use super::document::{ChannelMessages, Document, Message};
use serde_json::Value;
use spikard_core::{ProblemFieldError, SchemaValidator};
use std::sync::Arc;

/// The schemas of the messages that a channel receives and sends.
///
/// They are compiled once, when the route is described. Clones share them.
#[derive(Clone, Debug)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct ChannelSchemas {
    inbound: Option<MessageValidators>,
    outbound: Option<MessageValidators>,
}

/// Why an `AsyncAPI` document gives no schemas for a channel
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum AsyncApiError {
    /// The document is not `AsyncAPI` 3, or a part that the channel needs is missing
    #[error("not a valid AsyncAPI 3 document: {0}")]
    InvalidDocument(String),
    /// The document does not say which version of `AsyncAPI` it has
    #[error("missing required field: asyncapi")]
    MissingVersion,
    /// The version of the document is not the one that the parser reads
    #[error("unsupported AsyncAPI version: {0}, expected 3.0.0")]
    UnsupportedVersion(String),
    /// The document does not have the structure of `AsyncAPI` 3.0.0
    #[error("Failed to parse AsyncAPI spec: {0}")]
    Parse(#[source] serde_json::Error),
    /// The parsed document cannot be written as JSON
    #[error("Failed to serialize AsyncAPI spec for $ref resolution: {0}")]
    Serialize(#[source] serde_json::Error),
    /// The channel has no message with this name
    #[error("Message '{message}' not found on channel '{channel}'")]
    UnknownMessage {
        /// Name of the channel
        channel: String,
        /// Name of the message
        message: String,
    },
    /// The document has no such channel
    #[error("the document declares no channel named {0:?}")]
    UnknownChannel(String),
    /// No message of the channel has a schema
    #[error("channel {0:?} has no message with a payload schema")]
    NoMessages(String),
    /// The channel of a server-sent events route has schemas only for the messages that it receives
    #[error("channel {0:?} sends no message with a payload schema")]
    NoOutboundMessages(String),
    /// The `$ref` of a channel, an operation, a message or a payload points to nothing in the document
    #[error("reference {0:?} does not resolve")]
    UnresolvedReference(String),
    /// A schema cannot be compiled
    #[error("message {message:?} has an invalid schema: {reason}")]
    InvalidSchema {
        /// Name of the message, or `inbound` or `outbound` for a schema without a name
        message: String,
        /// Why the schema was refused
        reason: String,
    },
}

impl ChannelSchemas {
    /// The schemas that an `AsyncAPI` 3 document declares for `channel`, the name of the channel in the document.
    ///
    /// The document describes the application: a message with a `receive` operation is inbound, and one with a `send`
    /// operation is outbound. The reply of an operation goes in the other direction. A channel without operations uses all
    /// its messages in both directions.
    ///
    /// A message has to match one of the messages of its direction. One without a payload schema matches everything, and a
    /// direction without a schema is not checked. A server-sent event is checked against the messages that have its event
    /// name as their `name`, or as their key when they have no `name`, if there are any.
    ///
    /// # Errors
    ///
    /// Returns [`AsyncApiError`] when the document is not `AsyncAPI` 3 or has no such channel, when no message of the channel
    /// has a schema, or when a schema or a reference is not valid. A reference to another document does not resolve.
    pub fn from_asyncapi(spec: &Value, channel: &str) -> Result<Self, AsyncApiError> {
        let document = Document::new(spec);
        document.check_version()?;
        let schemas = match document.channel_messages(&document.channel(channel)?)? {
            ChannelMessages::Undirected(messages) => {
                let messages = MessageValidators::of_messages(messages)?;
                Self {
                    inbound: messages.clone(),
                    outbound: messages,
                }
            }
            ChannelMessages::Directed { inbound, outbound } => Self {
                inbound: MessageValidators::of_messages(inbound)?,
                outbound: MessageValidators::of_messages(outbound)?,
            },
        };
        if schemas.inbound.is_none() && schemas.outbound.is_none() {
            return Err(AsyncApiError::NoMessages(channel.to_string()));
        }
        Ok(schemas)
    }

    /// One schema for each direction. `None` does not check the messages of that direction.
    ///
    /// # Errors
    ///
    /// Returns [`AsyncApiError::InvalidSchema`] when a schema is not valid.
    pub fn new(inbound: Option<&Value>, outbound: Option<&Value>) -> Result<Self, AsyncApiError> {
        let compile = |direction: &str, schema: Option<&Value>| {
            schema
                .map(|schema| {
                    MessageValidator::compile(None, direction, schema).map(|one| MessageValidators::new(vec![one]))
                })
                .transpose()
        };
        Ok(Self {
            inbound: compile("inbound", inbound)?,
            outbound: compile("outbound", outbound)?,
        })
    }

    /// Whether the messages to a client are checked
    pub(crate) const fn has_outbound(&self) -> bool {
        self.outbound.is_some()
    }

    /// Check a message from a client. The failures do not contain the message.
    pub(crate) fn check_inbound(&self, message: &Value) -> Result<(), Vec<ProblemFieldError>> {
        self.inbound
            .as_ref()
            .map_or(Ok(()), |validators| validators.check(None, message))
    }

    /// Check a message to a client. `name` is the name of a server-sent event, which selects the message with that name.
    /// The failures do not contain the message.
    pub(crate) fn check_outbound(&self, name: Option<&str>, message: &Value) -> Result<(), Vec<ProblemFieldError>> {
        self.outbound
            .as_ref()
            .map_or(Ok(()), |validators| validators.check(name, message))
    }
}

/// The messages of one direction. A value has to match one of them.
#[derive(Clone, Debug)]
struct MessageValidators(Arc<[MessageValidator]>);

#[derive(Debug)]
struct MessageValidator {
    name: Option<String>,
    validator: SchemaValidator,
}

impl MessageValidator {
    /// `label` names the message in an error.
    fn compile(name: Option<String>, label: &str, schema: &Value) -> Result<Self, AsyncApiError> {
        SchemaValidator::new(schema.clone())
            .map(|validator| Self { name, validator })
            .map_err(|error| AsyncApiError::InvalidSchema {
                message: label.to_string(),
                reason: error.to_string(),
            })
    }
}

impl MessageValidators {
    fn new(validators: Vec<MessageValidator>) -> Self {
        Self(validators.into())
    }

    /// `None` when no message has a schema.
    fn of_messages(messages: Vec<Message>) -> Result<Option<Self>, AsyncApiError> {
        if messages.iter().all(|message| message.schema.is_none()) {
            return Ok(None);
        }
        let compile = |Message { name, schema }: Message| {
            let label = name.clone();
            MessageValidator::compile(Some(name), &label, &schema.unwrap_or(Value::Bool(true)))
        };
        let validators = messages.into_iter().map(compile).collect::<Result<_, _>>()?;
        Ok(Some(Self::new(validators)))
    }

    /// Check `value` against the messages called `name`, or against all when none is. When none matches, the failures are
    /// those of the message that comes closest.
    fn check(&self, name: Option<&str>, value: &Value) -> Result<(), Vec<ProblemFieldError>> {
        let is_named = |message: &&MessageValidator| name.is_some() && message.name.as_deref() == name;
        let narrowed = self.0.iter().any(|message| is_named(&message));

        let mut closest: Option<Vec<ProblemFieldError>> = None;
        for message in self.0.iter().filter(|message| !narrowed || is_named(message)) {
            let failures = message.validator.failures(value);
            if failures.is_empty() {
                return Ok(());
            }
            if closest.as_ref().is_none_or(|best| failures.len() < best.len()) {
                closest = Some(failures);
            }
        }
        closest.map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn requires(fields: &[&str]) -> Value {
        json!({"type": "object", "required": fields})
    }

    fn named(name: &str, fields: &[&str]) -> MessageValidator {
        MessageValidator::compile(Some(name.to_string()), name, &requires(fields)).expect("valid schema")
    }

    #[test]
    fn each_direction_has_its_own_schema() {
        let (inbound, outbound) = (requires(&["question"]), requires(&["answer"]));
        let schemas = ChannelSchemas::new(Some(&inbound), Some(&outbound)).expect("valid schemas");

        assert!(schemas.check_inbound(&json!({"question": 1})).is_ok());
        assert_eq!(
            schemas.check_inbound(&json!({"answer": 1})).map_err(|e| e.len()),
            Err(1)
        );
        assert!(schemas.check_outbound(None, &json!({"answer": 1})).is_ok());
        assert_eq!(
            schemas
                .check_outbound(None, &json!({"question": 1}))
                .map_err(|e| e.len()),
            Err(1)
        );
    }

    #[test]
    fn a_direction_without_a_schema_accepts_everything() {
        let schemas = ChannelSchemas::new(None, None).expect("no schemas");

        assert!(!schemas.has_outbound());
        assert!(schemas.check_inbound(&json!(1)).is_ok());
        assert!(schemas.check_outbound(Some("update"), &json!(1)).is_ok());
    }

    #[test]
    fn an_invalid_schema_is_reported_with_its_direction() {
        let schema = json!({"type": "no-such-type"});
        let error = ChannelSchemas::new(None, Some(&schema)).expect_err("invalid schema");

        assert!(
            matches!(&error, AsyncApiError::InvalidSchema { message, .. } if message == "outbound"),
            "{error}"
        );
    }

    #[test]
    fn a_value_has_to_match_one_of_the_messages() {
        let messages = MessageValidators::new(vec![named("created", &["id", "at"]), named("deleted", &["id"])]);

        assert!(messages.check(None, &json!({"id": 1})).is_ok());
        assert_eq!(messages.check(None, &json!({})).map_err(|e| e.len()), Err(1));
    }

    #[test]
    fn a_known_name_selects_its_message() {
        let messages = MessageValidators::new(vec![named("created", &["id", "at"]), named("deleted", &["id"])]);
        let value = json!({"id": 1});

        assert_eq!(messages.check(Some("created"), &value).map_err(|e| e.len()), Err(1));
        assert!(messages.check(Some("deleted"), &value).is_ok());
        assert!(messages.check(Some("unknown"), &value).is_ok());
    }

    /// A document with the channel `room` and the messages `Ask`, which needs a `question`, and `Answer`, which needs a
    /// `text`.
    fn document(operations: &Value) -> Value {
        json!({
            "asyncapi": "3.0.0",
            "info": {"title": "Room", "version": "1.0.0"},
            "channels": {
                "room": {
                    "messages": {
                        "Ask": {"$ref": "#/components/messages/Ask"},
                        "Answer": {"name": "answer", "payload": requires(&["text"])}
                    }
                }
            },
            "operations": operations,
            "components": {"messages": {"Ask": {"payload": requires(&["question"])}}}
        })
    }

    fn operation(action: &str, message: &str) -> Value {
        json!({
            "action": action,
            "channel": {"$ref": "#/channels/room"},
            "messages": [{"$ref": format!("#/channels/room/messages/{message}")}]
        })
    }

    /// Whether an `Ask` and an `Answer` pass, first from the client and then to it.
    fn accepted(document: &Value) -> [bool; 4] {
        let schemas = ChannelSchemas::from_asyncapi(document, "room").expect("valid document");
        let (ask, answer) = (json!({"question": 1}), json!({"text": 1}));
        [
            schemas.check_inbound(&ask).is_ok(),
            schemas.check_inbound(&answer).is_ok(),
            schemas.check_outbound(None, &ask).is_ok(),
            schemas.check_outbound(None, &answer).is_ok(),
        ]
    }

    #[test]
    fn receive_is_inbound_and_send_is_outbound() {
        let operations = json!({"ask": operation("receive", "Ask"), "answer": operation("send", "Answer")});

        assert_eq!(accepted(&document(&operations)), [true, false, false, true]);
    }

    #[test]
    fn a_reply_goes_in_the_other_direction() {
        let mut ask = operation("receive", "Ask");
        ask["reply"] = json!({"messages": [{"$ref": "#/channels/room/messages/Answer"}]});

        assert_eq!(accepted(&document(&json!({"ask": ask}))), [true, false, false, true]);
    }

    #[test]
    fn an_operation_without_a_list_uses_every_message_of_the_channel() {
        let operations = json!({
            "in": {"action": "receive", "channel": {"$ref": "#/channels/room"}},
            "out": operation("send", "Answer")
        });

        assert_eq!(accepted(&document(&operations)), [true, true, false, true]);
    }

    #[test]
    fn a_channel_without_operations_uses_its_messages_in_both_directions() {
        let document = document(&json!({}));

        assert_eq!(accepted(&document), [true; 4]);
        let schemas = ChannelSchemas::from_asyncapi(&document, "room").expect("valid document");
        assert!(schemas.check_inbound(&json!({})).is_err());
        assert!(schemas.check_outbound(None, &json!({})).is_err());
    }

    #[test]
    fn an_operation_of_another_channel_does_not_count() {
        let mut document = document(&json!({
            "other": {"action": "send", "channel": {"$ref": "#/channels/other~1room"}}
        }));
        document["channels"]["other/room"] = json!({"messages": {}});

        assert_eq!(accepted(&document), [true; 4]);
    }

    #[test]
    fn a_direction_that_no_operation_uses_is_not_checked() {
        let schemas = ChannelSchemas::from_asyncapi(&document(&json!({"answer": operation("send", "Answer")})), "room")
            .expect("valid document");

        assert!(schemas.check_inbound(&json!(1)).is_ok());
        assert!(schemas.has_outbound());
    }

    #[test]
    fn an_event_name_selects_a_message_by_its_name_or_its_key() {
        let schemas = ChannelSchemas::from_asyncapi(&document(&json!({})), "room").expect("valid document");
        let answer = json!({"text": 1});

        assert!(schemas.check_outbound(Some("answer"), &answer).is_ok());
        assert!(schemas.check_outbound(Some("Ask"), &answer).is_err());
        assert!(schemas.check_outbound(Some("other"), &answer).is_ok());
    }

    #[test]
    fn a_payload_can_refer_to_schemas_that_refer_to_each_other() {
        let mut document = document(&json!({}));
        document["channels"]["room"]["messages"] = json!({"Tree": {"payload": {"$ref": "#/components/schemas/Tree"}}});
        document["components"]["schemas"] = json!({
            "Tree": {
                "type": "object",
                "required": ["label"],
                "properties": {
                    "label": {"$ref": "#/components/schemas/Label%20text"},
                    "children": {"type": "array", "items": {"$ref": "#/components/schemas/Tree"}}
                }
            },
            "Label text": {"type": "string"}
        });
        let schemas = ChannelSchemas::from_asyncapi(&document, "room").expect("valid document");

        let valid = json!({"label": "a", "children": [{"label": "b"}]});
        assert!(schemas.check_inbound(&valid).is_ok());
        let failures = schemas
            .check_inbound(&json!({"label": "a", "children": [{"label": 1}]}))
            .expect_err("a label is text");
        let places: Vec<_> = failures.iter().map(|failure| failure.loc.join("/")).collect();
        assert_eq!(places, ["body/children/0/label"]);
    }

    #[test]
    fn a_message_without_a_schema_matches_everything_but_a_named_one_is_still_checked() {
        let mut document = document(&json!({}));
        document["channels"]["room"]["messages"]["Ping"] = json!({});
        let schemas = ChannelSchemas::from_asyncapi(&document, "room").expect("valid document");

        assert!(schemas.check_outbound(None, &json!({})).is_ok());
        assert!(schemas.check_outbound(Some("answer"), &json!({})).is_err());
    }

    #[test]
    fn the_schema_format_has_to_be_json_schema() {
        let with_format = |format: &str| {
            let mut document = document(&json!({}));
            document["channels"]["room"]["messages"]["Answer"]["payload"] =
                json!({"schemaFormat": format, "schema": requires(&["text"])});
            document
        };

        let known = with_format("application/schema+json;version=draft-07");
        assert_eq!(accepted(&known), [true; 4]);
        let avro = with_format("application/vnd.apache.avro;version=1.9.0");
        let error = ChannelSchemas::from_asyncapi(&avro, "room").expect_err("Avro");
        assert!(
            matches!(&error, AsyncApiError::InvalidSchema { message, reason } if message == "answer" && reason.contains("avro")),
            "{error}"
        );
    }

    #[test]
    fn a_document_without_usable_schemas_is_refused() {
        let error = |change: fn(&mut Value)| {
            let mut document = document(&json!({}));
            change(&mut document);
            ChannelSchemas::from_asyncapi(&document, "room")
                .expect_err("no schemas")
                .to_string()
        };

        assert_eq!(
            error(|document| document["asyncapi"] = json!("2.6.0")),
            "not a valid AsyncAPI 3 document: its `asyncapi` version is 2.6.0"
        );
        assert_eq!(
            error(|document| document["channels"] = json!({"lobby": {}})),
            "the document declares no channel named \"room\""
        );
        assert_eq!(
            error(|document| document["channels"]["room"]["messages"] = json!({"Ping": {}})),
            "channel \"room\" has no message with a payload schema"
        );
        assert_eq!(
            error(|document| document["components"] = json!({})),
            "reference \"#/components/messages/Ask\" does not resolve"
        );
        assert_eq!(
            error(|document| document["operations"]["ask"] = json!({"channel": {"$ref": "#/channels/room"}})),
            "not a valid AsyncAPI 3 document: operation \"ask\" has no action `send` or `receive`"
        );
    }

    #[test]
    fn a_broken_schema_is_reported_with_its_message() {
        for payload in [
            json!({"type": "no-such-type"}),
            json!({"items": {"$ref": "#/components/schemas/Missing"}}),
        ] {
            let mut document = document(&json!({}));
            document["channels"]["room"]["messages"]["Answer"]["payload"] = payload;

            let error = ChannelSchemas::from_asyncapi(&document, "room").expect_err("invalid schema");

            assert!(
                matches!(&error, AsyncApiError::InvalidSchema { message, .. } if message == "answer"),
                "{error}"
            );
        }
    }
}
