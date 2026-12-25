//! The schemas that check the messages of one channel while the server runs.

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

/// Why an AsyncAPI document gives no schemas for a channel
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum AsyncApiError {
    /// The document has no such channel
    #[error("the document declares no channel named {0:?}")]
    UnknownChannel(String),
    /// No message of the channel has a schema
    #[error("channel {0:?} has no message with a payload schema")]
    NoMessages(String),
    /// A `$ref` points to nothing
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
    /// The schemas that an AsyncAPI 3 document declares for `channel`, the name of the channel in the document.
    ///
    /// The document describes the application: a message with a `receive` operation is inbound, and one with a `send`
    /// operation is outbound. A channel without operations uses all its messages in both directions.
    ///
    /// # Errors
    ///
    /// Returns [`AsyncApiError`] when the document has no such channel, when no message of the channel has a schema, or
    /// when a schema or a reference is not valid.
    pub fn from_asyncapi(spec: &Value, channel: &str) -> Result<Self, AsyncApiError> {
        todo!("compile the messages of channel {channel:?} of {spec}")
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
            .map_err(|reason| AsyncApiError::InvalidSchema {
                message: label.to_string(),
                reason,
            })
    }
}

impl MessageValidators {
    fn new(validators: Vec<MessageValidator>) -> Self {
        Self(validators.into())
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
}
