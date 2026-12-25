//! A `tracing` layer that keeps the events this workspace's crates emit.
//!
//! Included by path from test binaries that install it as the global subscriber, the way an
//! application would. It does not install a `log` bridge, so records from dependencies that use
//! the `log` crate are not captured.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::{LookupSpan, Scope};

const WAIT_LIMIT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// One recorded event. The message is the field named `message`.
#[derive(Clone, Debug)]
pub struct CapturedEvent {
    pub level: Level,
    pub fields: BTreeMap<String, String>,
    /// The fields that the spans around the event were created with. An inner span wins.
    pub span_fields: BTreeMap<String, String>,
}

impl CapturedEvent {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }

    pub fn has_message(&self, message: &str) -> bool {
        self.field("message") == Some(message)
    }
}

/// Shared store of recorded events; clones see the same events.
#[derive(Clone, Default)]
pub struct CapturedLogs {
    events: Arc<Mutex<Vec<CapturedEvent>>>,
}

impl CapturedLogs {
    /// Install a capturing subscriber for the whole process. Call it once per test binary.
    pub fn install_globally() -> Self {
        let logs = Self::default();
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(logs.clone()))
            .expect("no other global subscriber is installed in this test binary");
        logs
    }

    pub fn events(&self) -> Vec<CapturedEvent> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Wait until an event matches and return it.
    pub async fn wait_for<F>(&self, matches: F) -> CapturedEvent
    where
        F: Fn(&CapturedEvent) -> bool + Send + Sync,
    {
        let poll = async {
            loop {
                if let Some(event) = self.events().into_iter().find(|event| matches(event)) {
                    return event;
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        };
        tokio::time::timeout(WAIT_LIMIT, poll)
            .await
            .expect("the expected event was not logged in time")
    }
}

impl<S: Subscriber + for<'lookup> LookupSpan<'lookup>> Layer<S> for CapturedLogs {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let mut visitor = FieldVisitor::default();
        attributes.record(&mut visitor);
        if let Some(span) = context.span(id) {
            span.extensions_mut().insert(visitor);
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        if !event.metadata().target().starts_with("spikard") {
            return;
        }
        let mut visitor = FieldVisitor::default();
        event.record(&mut visitor);
        let mut span_fields = BTreeMap::new();
        for span in context.event_scope(event).into_iter().flat_map(Scope::from_root) {
            if let Some(recorded) = span.extensions().get::<FieldVisitor>() {
                span_fields.extend(recorded.fields.clone());
            }
        }
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(CapturedEvent {
                level: *event.metadata().level(),
                fields: visitor.fields,
                span_fields,
            });
    }
}

#[derive(Default)]
struct FieldVisitor {
    fields: BTreeMap<String, String>,
}

impl Visit for FieldVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.fields.insert(field.name().to_string(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.fields.insert(field.name().to_string(), format!("{value:?}"));
    }
}
