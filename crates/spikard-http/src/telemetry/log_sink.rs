//! A log sink: the events of Spikard, handed to a function of the application.
//!
//! It is for an application that cannot install a `tracing` subscriber of its own, such as one that a language binding
//! runs. Nothing is installed until the application calls [`install`].
//!
//! The sink runs on a thread of its own. An event waits for it in a bounded queue, so a slow sink never holds up a
//! request. When the queue is full, the **new** event is dropped and counted in [`LogSinkHandle::dropped_events`]; the
//! events that already wait are kept.

use super::names;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber};
use tracing_subscriber::Registry;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

/// The number of events that can wait for a sink, unless the configuration says otherwise.
const DEFAULT_QUEUE_CAPACITY: usize = 1024;

/// The field of an event that holds its text.
const MESSAGE_FIELD: &str = "message";

thread_local! {
    static ON_SINK_THREAD: Cell<bool> = const { Cell::new(false) };
}

/// The severity of an event, from the most severe to the least.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum LogLevel {
    /// A failure
    Error,
    /// Something that needs attention
    Warn,
    /// The normal course of the server
    #[default]
    Info,
    /// Detail for the search of a fault
    Debug,
    /// Every detail
    Trace,
}

impl LogLevel {
    const fn filter(self) -> LevelFilter {
        match self {
            Self::Error => LevelFilter::ERROR,
            Self::Warn => LevelFilter::WARN,
            Self::Info => LevelFilter::INFO,
            Self::Debug => LevelFilter::DEBUG,
            Self::Trace => LevelFilter::TRACE,
        }
    }

    const fn of(level: tracing::Level) -> Self {
        match level {
            tracing::Level::ERROR => Self::Error,
            tracing::Level::WARN => Self::Warn,
            tracing::Level::INFO => Self::Info,
            tracing::Level::DEBUG => Self::Debug,
            _ => Self::Trace,
        }
    }
}

/// One event, as the sink receives it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct LogRecord {
    /// The severity
    pub level: LogLevel,
    /// The part of Spikard that emitted the event, usually a Rust module path
    pub target: String,
    /// The text of the event, empty when it has none
    pub message: String,
    /// The other fields of the event, by name, each as text
    pub fields: BTreeMap<String, String>,
    /// The ID of the request that the event belongs to, if it belongs to one and the request has an ID
    pub request_id: Option<String>,
}

/// Receives the events of Spikard. A function or closure that takes a [`LogRecord`] is one.
///
/// It is called on one thread, one event at a time, in the order of the queue. A panic in it loses that event only.
/// Events that it causes on its own thread do not reach it again.
#[cfg_attr(alef, alef(skip))]
pub trait LogSink: Send + 'static {
    /// Handle one event.
    fn log(&self, record: LogRecord);
}

impl<F: Fn(LogRecord) + Send + 'static> LogSink for F {
    fn log(&self, record: LogRecord) {
        self(record);
    }
}

/// What reaches a log sink, and how much of it can wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct LogSinkConfig {
    /// The least severe level that reaches the sink, [`LogLevel::Info`] by default. A less severe event is not built.
    pub min_level: LogLevel,
    /// The number of events that can wait for the sink, 1024 by default, and at least 1
    pub queue_capacity: usize,
}

impl LogSinkConfig {
    /// Set [`Self::min_level`].
    #[must_use]
    pub const fn with_min_level(mut self, min_level: LogLevel) -> Self {
        self.min_level = min_level;
        self
    }

    /// Set [`Self::queue_capacity`].
    #[must_use]
    pub const fn with_queue_capacity(mut self, queue_capacity: usize) -> Self {
        self.queue_capacity = queue_capacity;
        self
    }
}

impl Default for LogSinkConfig {
    fn default() -> Self {
        Self {
            min_level: LogLevel::Info,
            queue_capacity: DEFAULT_QUEUE_CAPACITY,
        }
    }
}

/// What the application keeps of an installed log sink. Clones describe the same sink.
///
/// Dropping it does not remove the sink, which stays until the process ends.
#[derive(Clone, Debug)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct LogSinkHandle {
    dropped: Arc<AtomicU64>,
}

impl LogSinkHandle {
    /// The number of events that were dropped because the queue was full, since the sink was installed.
    #[must_use]
    pub fn dropped_events(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// Why a log sink could not be installed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum LogSinkError {
    /// The queue cannot hold an event.
    #[error("the queue of a log sink needs a capacity of at least 1")]
    ZeroCapacity,
    /// The process has a `tracing` subscriber, and it can have only one.
    #[error("the process already has a tracing subscriber")]
    SubscriberAlreadySet,
    /// The thread of the sink did not start.
    #[error("could not start the thread of the log sink")]
    Thread(#[source] io::Error),
}

/// Send the events of Spikard to `sink`, by installing the `tracing` subscriber of the process.
///
/// Only events of the Spikard crates reach the sink. Call it once, before the application runs. Spikard never calls it.
/// An application that has its own subscriber does not need it.
///
/// Queued events are lost when the process ends before the sink took them.
///
/// # Errors
///
/// Returns [`LogSinkError::ZeroCapacity`] for a queue capacity of 0, [`LogSinkError::SubscriberAlreadySet`] when the
/// process has a subscriber, this one included, and [`LogSinkError::Thread`] when the thread cannot start.
#[cfg_attr(alef, alef(skip))]
pub fn install(config: LogSinkConfig, sink: impl LogSink) -> Result<LogSinkHandle, LogSinkError> {
    if config.queue_capacity == 0 {
        return Err(LogSinkError::ZeroCapacity);
    }
    let (queue, records) = sync_channel(config.queue_capacity);
    let dropped = Arc::new(AtomicU64::new(0));
    let layer = SinkLayer {
        max_level: config.min_level.filter(),
        queue,
        dropped: Arc::clone(&dropped),
    };
    // ~keep If the subscriber is refused, it is dropped with the sender, and the thread ends.
    thread::Builder::new()
        .name("spikard-log-sink".to_string())
        .spawn(move || deliver(&records, &sink))
        .map_err(LogSinkError::Thread)?;
    tracing::subscriber::set_global_default(Registry::default().with(layer))
        .map_err(|_| LogSinkError::SubscriberAlreadySet)?;
    Ok(LogSinkHandle { dropped })
}

fn deliver(records: &Receiver<LogRecord>, sink: &impl LogSink) {
    ON_SINK_THREAD.set(true);
    for record in records {
        // ~keep A panic of the sink must not end the thread, or every later event would be lost without a count.
        // ~keep The payload of the panic is dropped under a guard too: its `Drop` can panic.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| sink.log(record)))
            && let Err(second) = catch_unwind(AssertUnwindSafe(|| drop(payload)))
        {
            std::mem::forget(second);
        }
    }
}

/// The layer that fills the queue.
struct SinkLayer {
    max_level: LevelFilter,
    queue: SyncSender<LogRecord>,
    dropped: Arc<AtomicU64>,
}

impl SinkLayer {
    /// The events of Spikard up to the level, and the spans that tell which request an event belongs to.
    ///
    /// The level does not apply to these spans: a sink for errors only still gets the request ID. The connection spans
    /// carry the request span into the tasks of a connection.
    fn wants(&self, metadata: &Metadata<'_>) -> bool {
        if !is_spikard(metadata.target()) {
            return false;
        }
        if metadata.is_span() {
            [
                names::REQUEST_SPAN,
                names::SSE_CONNECTION_SPAN,
                names::WEBSOCKET_CONNECTION_SPAN,
                names::GRPC_CALL_SPAN,
            ]
            .iter()
            .any(|span| span.name == metadata.name())
        } else {
            *metadata.level() <= self.max_level
        }
    }
}

/// Whether the target is of a Spikard crate: `spikard`, `spikard::…` or `spikard_…`.
fn is_spikard(target: &str) -> bool {
    target
        .strip_prefix("spikard")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('_') || rest.starts_with("::"))
}

/// The ID of the request, which its span keeps.
struct RequestId(String);

impl<S: Subscriber + for<'lookup> LookupSpan<'lookup>> Layer<S> for SinkLayer {
    // ~keep `never` is cached at the callsite, so a filtered event costs one load.
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if self.wants(metadata) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>, _context: Context<'_, S>) -> bool {
        self.wants(metadata)
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        // ~keep The spans that `wants` keeps have the level `info`.
        Some(self.max_level.max(LevelFilter::INFO))
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        if attributes.metadata().name() != names::REQUEST_SPAN.name {
            return;
        }
        let mut visitor = RequestIdVisitor::default();
        attributes.record(&mut visitor);
        if let Some(request_id) = visitor.0
            && let Some(span) = context.span(id)
        {
            span.extensions_mut().insert(RequestId(request_id));
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        if ON_SINK_THREAD.get() {
            return;
        }
        let request_id = context
            .event_scope(event)
            .and_then(|mut scope| scope.find_map(|span| span.extensions().get::<RequestId>().map(|id| id.0.clone())));
        let mut fields = Fields::default();
        event.record(&mut fields);
        let record = LogRecord {
            level: LogLevel::of(*event.metadata().level()),
            target: event.metadata().target().to_string(),
            message: fields.0.remove(MESSAGE_FIELD).unwrap_or_default(),
            fields: fields.0,
            request_id,
        };
        if let Err(TrySendError::Full(_)) = self.queue.try_send(record) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The request ID among the fields of a request span. The other fields are not formatted.
#[derive(Default)]
struct RequestIdVisitor(Option<String>);

impl Visit for RequestIdVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == names::HTTP_REQUEST_ID.name {
            self.0 = Some(value.to_string());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == names::HTTP_REQUEST_ID.name {
            self.0 = Some(format!("{value:?}"));
        }
    }
}

/// The fields of an event or a span, as text.
#[derive(Default)]
struct Fields(BTreeMap<String, String>);

impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_string(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.insert(field.name().to_string(), format!("{value:?}"));
    }
}
