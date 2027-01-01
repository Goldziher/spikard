//! Routes that send server-sent events.
//!
//! An [`SseProducerFactory`] creates one [`SseEventProducer`] for each connection, so the state of a connection is in the
//! producer itself and every client gets all events. An [`EventStream`] is a producer too: its sender can be in any task.
//!
//! ```
//! use serde_json::json;
//! use spikard_http::sse::{SseContext, SseEvent, SseEventProducer, SseRoute};
//! use spikard_http::__private::RouterBuilder;
//! use spikard_http::ServerConfig;
//!
//! struct Countdown(u32);
//!
//! impl SseEventProducer for Countdown {
//!     async fn next_event(&mut self) -> Option<SseEvent> {
//!         self.0 = self.0.checked_sub(1)?;
//!         Some(SseEvent::new(json!({"left": self.0})))
//!     }
//! }
//!
//! let mut router = RouterBuilder::new(ServerConfig::default());
//! router.sse(SseRoute::new("/countdown", |_context: SseContext| async { Ok(Countdown(3)) }));
//! ```

mod config;
mod context;
mod runtime;
#[cfg(test)]
mod tests;

pub use config::SseConfig;
pub use context::SseContext;
pub use spikard_core::SseEvent;

use crate::asyncapi::{AsyncApiError, ChannelSchemas};
use crate::error::{ConfigError, Error};
use crate::server::route_table::template_of;
use axum::routing::MethodRouter;
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use serde_json::Value;
use spikard_core::EventStream;
use std::fmt;
use std::future::Future;
use std::sync::Arc;

/// Produces the events of one connection.
#[cfg_attr(alef, alef(skip))]
pub trait SseEventProducer: Send + 'static {
    /// Wait for the next event. `None` ends the stream, and a browser then connects again.
    ///
    /// The server drops the call when the client goes away. A panic ends the stream.
    fn next_event(&mut self) -> impl Future<Output = Option<SseEvent>> + Send;

    /// Called once when the connection is over: after the last event, or when the client is gone. The
    /// [`Cancellation`](crate::Cancellation) of the connection has fired by then.
    fn on_disconnect(&mut self) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// The error of a stream goes to the log and ends the connection.
impl SseEventProducer for EventStream {
    async fn next_event(&mut self) -> Option<SseEvent> {
        match self.boxed_mut().next().await? {
            Ok(event) => Some(event),
            Err(error) => {
                tracing::error!(%error, "the event stream failed");
                None
            }
        }
    }
}

/// Creates the producer of each connection.
///
/// An async function or closure that takes an [`SseContext`] and returns a `Result<impl SseEventProducer, Error>` is a
/// factory.
#[cfg_attr(alef, alef(skip))]
pub trait SseProducerFactory: Send + Sync + 'static {
    /// The producer of one connection
    type Producer: SseEventProducer;

    /// Accept or refuse a connection. This runs before the server sends the head of the response, so an error is an
    /// ordinary problem response with its own status.
    fn connect(&self, context: SseContext) -> impl Future<Output = Result<Self::Producer, Error>> + Send;
}

impl<F, Fut, P> SseProducerFactory for F
where
    F: Fn(SseContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<P, Error>> + Send,
    P: SseEventProducer,
{
    type Producer = P;

    fn connect(&self, context: SseContext) -> impl Future<Output = Result<Self::Producer, Error>> + Send {
        self(context)
    }
}

/// A route that sends server-sent events: a path, the factory of its producers, and its settings.
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct SseRoute<F> {
    path: String,
    factory: F,
    options: RouteOptions,
}

#[derive(Clone, Debug, Default)]
struct RouteOptions {
    config: Option<SseConfig>,
    schemas: Option<ChannelSchemas>,
}

impl<F: SseProducerFactory> SseRoute<F> {
    /// Describe a route. The build of the application checks the path.
    #[must_use]
    pub fn new(path: impl Into<String>, factory: F) -> Self {
        Self {
            path: path.into(),
            factory,
            options: RouteOptions::default(),
        }
    }

    /// Replace `ServerConfig::sse` for this route. No value of the server settings applies then.
    #[must_use]
    pub fn config(mut self, config: SseConfig) -> Self {
        self.options.config = Some(config);
        self
    }

    /// Check the data of the events with the outbound schemas. The client does not get an event that does not match, and
    /// the stream goes on. The log has the failure. Inbound schemas have no effect.
    #[must_use]
    pub fn schemas(mut self, schemas: ChannelSchemas) -> Self {
        self.options.schemas = Some(schemas);
        self
    }

    /// Check the events with the schemas that an `AsyncAPI` document declares for `channel`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`ChannelSchemas::from_asyncapi`], and [`AsyncApiError::NoOutboundMessages`] when the
    /// channel has schemas only for messages with a `receive` operation. The document describes the server, not the
    /// client.
    pub fn from_asyncapi(self, spec: &Value, channel: &str) -> Result<Self, AsyncApiError> {
        let schemas = ChannelSchemas::from_asyncapi(spec, channel)?;
        if !schemas.has_outbound() {
            return Err(AsyncApiError::NoOutboundMessages(channel.to_string()));
        }
        Ok(self.schemas(schemas))
    }

    /// Forget the type of the factory, so that routes with different producers fit in one list.
    pub(crate) fn erase(self) -> ErasedSseRoute {
        ErasedSseRoute {
            path: self.path,
            factory: Arc::new(self.factory),
            options: self.options,
        }
    }
}

impl<F> fmt::Debug for SseRoute<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SseRoute")
            .field("path", &self.path)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// An [`SseRoute`] without the type of its factory.
pub(crate) struct ErasedSseRoute {
    path: String,
    factory: Arc<dyn DynSseFactory>,
    options: RouteOptions,
}

impl ErasedSseRoute {
    /// The path without type hints
    pub(crate) fn template(&self) -> String {
        template_of(&self.path)
    }

    /// Build the service of the route. `defaults` applies when the route has no settings of its own.
    pub(crate) fn into_service(self, defaults: &SseConfig) -> Result<MethodRouter, ConfigError> {
        let template = self.template();
        let settings = self.options.config.as_ref().map_or_else(
            || defaults.resolve("sse"),
            |config| config.resolve(&format!("routes[{template}].sse")),
        )?;
        Ok(runtime::service(runtime::Endpoint {
            template: template.into(),
            factory: self.factory,
            schemas: self.options.schemas,
            settings,
        }))
    }
}

/// [`SseProducerFactory`] as a trait object.
pub(crate) trait DynSseFactory: Send + Sync {
    fn dyn_connect(&self, context: SseContext) -> BoxFuture<'_, Result<Box<dyn DynSseProducer>, Error>>;
}

impl<F: SseProducerFactory> DynSseFactory for F {
    fn dyn_connect(&self, context: SseContext) -> BoxFuture<'_, Result<Box<dyn DynSseProducer>, Error>> {
        Box::pin(async move {
            let producer = self.connect(context).await?;
            Ok(Box::new(producer) as Box<dyn DynSseProducer>)
        })
    }
}

/// [`SseEventProducer`] as a trait object. The names differ, so that a call is never ambiguous.
pub(crate) trait DynSseProducer: Send {
    fn dyn_next_event(&mut self) -> BoxFuture<'_, Option<SseEvent>>;

    fn dyn_disconnect(&mut self) -> BoxFuture<'_, ()>;
}

impl<P: SseEventProducer> DynSseProducer for P {
    fn dyn_next_event(&mut self) -> BoxFuture<'_, Option<SseEvent>> {
        Box::pin(self.next_event())
    }

    fn dyn_disconnect(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(self.on_disconnect())
    }
}
