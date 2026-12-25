//! One Server-Sent Event.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// One Server-Sent Event with a JSON payload
///
/// A client receives it as this text:
/// ```text
/// event: update
/// data: {"count":1}
/// id: event-1
/// retry: 3000
/// ```
///
/// The setters and `Deserialize` reject a line break in the event type or the ID, because it would start another
/// field of the event stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SseEventFields")]
#[non_exhaustive]
pub struct SseEvent {
    event_type: Option<String>,
    data: Value,
    id: Option<String>,
    retry: Option<u64>,
}

/// A value that the event stream format cannot carry
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidSseField {
    /// The event type contains a line break
    #[error("an event type must not contain a line break")]
    EventType,
    /// The event ID contains a line break or a NUL character
    #[error("an event ID must not contain a line break or a NUL character")]
    Id,
}

#[derive(Deserialize)]
struct SseEventFields {
    event_type: Option<String>,
    data: Value,
    id: Option<String>,
    retry: Option<u64>,
}

impl TryFrom<SseEventFields> for SseEvent {
    type Error = InvalidSseField;

    fn try_from(fields: SseEventFields) -> Result<Self, Self::Error> {
        let mut event = match fields.event_type {
            Some(event_type) => Self::with_type(event_type, fields.data)?,
            None => Self::new(fields.data),
        };
        if let Some(id) = fields.id {
            event = event.with_id(id)?;
        }
        event.retry = fields.retry;
        Ok(event)
    }
}

impl SseEvent {
    /// Create an event without a type; browsers dispatch it as `message`.
    #[must_use]
    pub const fn new(data: Value) -> Self {
        Self {
            event_type: None,
            data,
            id: None,
            retry: None,
        }
    }

    /// Create an event with a type.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSseField::EventType`] when the type contains a line break.
    pub fn with_type(event_type: impl Into<String>, data: Value) -> Result<Self, InvalidSseField> {
        let event_type = event_type.into();
        if event_type.contains(['\r', '\n']) {
            return Err(InvalidSseField::EventType);
        }
        Ok(Self {
            event_type: Some(event_type),
            ..Self::new(data)
        })
    }

    /// Set the ID that a client sends back as `Last-Event-ID` when it reconnects.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSseField::Id`] when the ID contains a line break or a NUL character.
    pub fn with_id(mut self, id: impl Into<String>) -> Result<Self, InvalidSseField> {
        let id = id.into();
        if id.contains(['\r', '\n', '\0']) {
            return Err(InvalidSseField::Id);
        }
        self.id = Some(id);
        Ok(self)
    }

    /// Set how long a client waits before it reconnects, in whole milliseconds.
    #[must_use]
    pub fn with_retry(mut self, retry: Duration) -> Self {
        self.retry = Some(u64::try_from(retry.as_millis()).unwrap_or(u64::MAX));
        self
    }

    /// The event type
    #[must_use]
    pub fn event_type(&self) -> Option<&str> {
        self.event_type.as_deref()
    }

    /// The payload
    #[must_use]
    pub const fn data(&self) -> &Value {
        &self.data
    }

    /// The event ID
    #[must_use]
    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// How long a client waits before it reconnects
    #[must_use]
    pub fn retry(&self) -> Option<Duration> {
        self.retry.map(Duration::from_millis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accessors_return_what_the_setters_got() {
        let event = SseEvent::with_type("update", json!({"count": 1}))
            .unwrap()
            .with_id("event-1")
            .unwrap()
            .with_retry(Duration::from_micros(3_000_900));

        assert_eq!(event.event_type(), Some("update"));
        assert_eq!(event.data(), &json!({"count": 1}));
        assert_eq!(event.id(), Some("event-1"));
        assert_eq!(event.retry(), Some(Duration::from_secs(3)));

        let plain = SseEvent::new(json!(null));
        assert_eq!((plain.event_type(), plain.id(), plain.retry()), (None, None, None));
    }

    #[test]
    fn line_breaks_are_rejected() {
        for text in ["a\nb", "a\rb", "a\r\nb", "\n"] {
            assert_eq!(
                SseEvent::with_type(text, json!(1)),
                Err(InvalidSseField::EventType),
                "{text:?}"
            );
            assert_eq!(
                SseEvent::new(json!(1)).with_id(text),
                Err(InvalidSseField::Id),
                "{text:?}"
            );
        }
        assert_eq!(SseEvent::new(json!(1)).with_id("a\0b"), Err(InvalidSseField::Id));
    }

    #[test]
    fn the_json_form_round_trips() {
        let event = SseEvent::with_type("update", json!([1])).unwrap().with_id("7").unwrap();
        let value = serde_json::to_value(&event).unwrap();

        assert_eq!(
            value,
            json!({"event_type": "update", "data": [1], "id": "7", "retry": null})
        );
        assert_eq!(serde_json::from_value::<SseEvent>(value).unwrap(), event);
    }

    #[test]
    fn deserialization_applies_the_rules_of_the_setters() {
        let minimal: SseEvent = serde_json::from_value(json!({"data": 1, "retry": 1500})).unwrap();
        assert_eq!(minimal, SseEvent::new(json!(1)).with_retry(Duration::from_millis(1500)));

        for value in [
            json!({"data": 1, "event_type": "a\nb"}),
            json!({"data": 1, "id": "a\u{0}b"}),
            json!({"id": "1"}),
        ] {
            assert!(serde_json::from_value::<SseEvent>(value.clone()).is_err(), "{value}");
        }
    }
}
