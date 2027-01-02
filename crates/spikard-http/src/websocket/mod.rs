//! WebSocket routes.
//!
//! A [`WebSocketHandlerFactory`] creates one [`WebSocketHandler`] for each connection, so the state of a connection is in
//! the handler itself. The handler sends through its [`WebSocketSender`] at any time, also without a message of the client.
//!
//! ```
//! use spikard_http::websocket::{WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender};
//! use spikard_http::__private::RouterBuilder;
//! use spikard_http::{Error, ServerConfig};
//!
//! struct Counter {
//!     received: u32,
//! }
//!
//! impl WebSocketHandler for Counter {
//!     async fn on_message(&mut self, socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
//!         self.received += 1;
//!         socket.send_json(&self.received).await.map_err(Error::internal)
//!     }
//! }
//!
//! let mut router = RouterBuilder::new(ServerConfig::default());
//! router.websocket(WebSocketRoute::new("/count", |_context: WebSocketContext| async {
//!     Ok(Counter { received: 0 })
//! }));
//! ```

mod config;
mod context;
mod message;
mod runtime;
mod sender;
#[cfg(test)]
mod tests;

pub use config::WebSocketConfig;
pub use context::WebSocketContext;
pub use message::{CloseFrame, CloseReason, InvalidCloseFrame, MessageFormat, WebSocketPayload, WebSocketSendError};
pub use sender::WebSocketSender;

use crate::asyncapi::{AsyncApiError, ChannelSchemas};
use crate::error::{ConfigError, Error};
use crate::server::route_table::template_of;
use axum::routing::MethodRouter;
use futures_util::future::BoxFuture;
use serde_json::Value;
use spikard_core::CorsConfig;
use std::fmt;
use std::future::Future;
use std::sync::Arc;

/// Handles one connection.
///
/// The server calls the methods one after the other; work that takes long belongs in a task that holds a clone of the
/// sender. An error or a panic of `on_open` or `on_message` closes the connection with code 1011, and only the log has
/// the cause.
///
/// While `on_message` runs, the server reads ahead, so that it sees a client that leaves. It stops after 64 messages, or
/// with the message that brings them to 256 KiB or more, so they can take more than that by one message. The [`Cancellation`](crate::Cancellation) of the connection fires then. The handler still
/// gets the messages that the client had sent, and can no longer answer them: an error of a send to that client is
/// ignored. A call that takes more than one second after the client left is dropped, with the messages that wait. The
/// exception is a handler that closed the connection itself: the answer of the client is then expected, and the call
/// runs to its end. A
/// client that sent more than the server reads ahead is seen to be gone only when the handler catches up, or at the idle
/// timeout.
#[cfg_attr(alef, alef(skip))]
pub trait WebSocketHandler: Send + 'static {
    /// Called once, before any message of the client.
    fn on_open(&mut self, _socket: &WebSocketSender) -> impl Future<Output = Result<(), Error>> + Send {
        async { Ok(()) }
    }

    /// Called for each message of the client, in the order of arrival.
    fn on_message(
        &mut self,
        socket: &WebSocketSender,
        message: WebSocketPayload,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Called once when the connection is over, whatever ended it. The [`Cancellation`](crate::Cancellation) of the
    /// connection has fired by then, and the sender takes no more messages.
    ///
    /// When the server aborts its connections at the end of a shutdown, this has one second.
    fn on_close(&mut self, _reason: CloseReason) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// Creates the handler of each connection.
///
/// An async function or closure that takes a [`WebSocketContext`] and returns a `Result<impl WebSocketHandler, Error>`
/// is a factory.
#[cfg_attr(alef, alef(skip))]
pub trait WebSocketHandlerFactory: Send + Sync + 'static {
    /// The handler of one connection
    type Handler: WebSocketHandler;

    /// Accept or refuse a connection. This runs before the server answers the handshake, so an error is an ordinary
    /// problem response with its own status.
    fn connect(&self, context: WebSocketContext) -> impl Future<Output = Result<Self::Handler, Error>> + Send;
}

impl<F, Fut, H> WebSocketHandlerFactory for F
where
    F: Fn(WebSocketContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<H, Error>> + Send,
    H: WebSocketHandler,
{
    type Handler = H;

    fn connect(&self, context: WebSocketContext) -> impl Future<Output = Result<Self::Handler, Error>> + Send {
        self(context)
    }
}

/// A WebSocket route: a path, the factory of its handlers, and its settings.
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct WebSocketRoute<F> {
    path: String,
    factory: F,
    options: RouteOptions,
}

#[derive(Clone, Debug, Default)]
struct RouteOptions {
    format: MessageFormat,
    config: Option<WebSocketConfig>,
    cors: Option<CorsConfig>,
    schemas: Option<ChannelSchemas>,
}

impl<F: WebSocketHandlerFactory> WebSocketRoute<F> {
    /// Describe a route. The build of the application checks the path.
    #[must_use]
    pub fn new(path: impl Into<String>, factory: F) -> Self {
        Self {
            path: path.into(),
            factory,
            options: RouteOptions::default(),
        }
    }

    /// Set what the server does with a message before the handler gets it. The schemas of [`schemas`](Self::schemas)
    /// need [`MessageFormat::Json`], so this has no effect on a route that has them.
    #[must_use]
    #[allow(
        clippy::missing_const_for_fn,
        reason = "`const` on a public function is a promise to keep it"
    )]
    pub fn format(mut self, format: MessageFormat) -> Self {
        self.options.format = format;
        self
    }

    /// Replace `ServerConfig::websocket` for this route. No value of the server settings applies then.
    #[must_use]
    pub fn config(mut self, config: WebSocketConfig) -> Self {
        self.options.config = Some(config);
        self
    }

    /// Accept the pages that a CORS policy lists, when `WebSocketConfig::allowed_origins` is not set. A policy with
    /// `*` is not taken over: the route then accepts its own origin only.
    #[must_use]
    pub fn cors(mut self, cors: CorsConfig) -> Self {
        self.options.cors = Some(cors);
        self
    }

    /// Check the messages in both directions. The route then uses [`MessageFormat::Json`].
    ///
    /// The client gets a problem document for a message that does not match, and the connection stays open. The handler
    /// gets [`WebSocketSendError::Schema`] for one of its own.
    #[must_use]
    pub fn schemas(mut self, schemas: ChannelSchemas) -> Self {
        self.options.schemas = Some(schemas);
        self
    }

    /// Check the messages with the schemas that an `AsyncAPI` document declares for `channel`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`ChannelSchemas::from_asyncapi`].
    pub fn from_asyncapi(self, spec: &Value, channel: &str) -> Result<Self, AsyncApiError> {
        Ok(self.schemas(ChannelSchemas::from_asyncapi(spec, channel)?))
    }

    /// Forget the type of the factory, so that routes with different handlers fit in one list.
    pub(crate) fn erase(self) -> ErasedWebSocketRoute {
        ErasedWebSocketRoute {
            path: self.path,
            factory: Arc::new(self.factory),
            options: self.options,
        }
    }
}

impl<F> fmt::Debug for WebSocketRoute<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebSocketRoute")
            .field("path", &self.path)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// A [`WebSocketRoute`] without the type of its factory.
pub(crate) struct ErasedWebSocketRoute {
    path: String,
    factory: Arc<dyn DynWebSocketFactory>,
    options: RouteOptions,
}

impl ErasedWebSocketRoute {
    /// The path without type hints
    pub(crate) fn template(&self) -> String {
        template_of(&self.path)
    }

    /// Build the service of the route. `defaults` applies when the route has no settings of its own.
    pub(crate) fn into_service(self, defaults: &WebSocketConfig) -> Result<MethodRouter, ConfigError> {
        let template = self.template();
        let RouteOptions {
            format,
            config,
            cors,
            schemas,
        } = self.options;
        let settings = config.as_ref().map_or_else(
            || defaults.resolve("websocket", cors.as_ref()),
            |config| config.resolve(&format!("routes[{template}].websocket"), cors.as_ref()),
        )?;
        let format = if schemas.is_some() { MessageFormat::Json } else { format };
        Ok(runtime::service(runtime::Endpoint {
            template: template.into(),
            factory: self.factory,
            format,
            schemas,
            settings,
        }))
    }
}

/// [`WebSocketHandlerFactory`] as a trait object.
pub(crate) trait DynWebSocketFactory: Send + Sync {
    fn dyn_connect(&self, context: WebSocketContext) -> BoxFuture<'_, Result<Box<dyn DynWebSocketHandler>, Error>>;
}

impl<F: WebSocketHandlerFactory> DynWebSocketFactory for F {
    fn dyn_connect(&self, context: WebSocketContext) -> BoxFuture<'_, Result<Box<dyn DynWebSocketHandler>, Error>> {
        Box::pin(async move {
            let handler = self.connect(context).await?;
            Ok(Box::new(handler) as Box<dyn DynWebSocketHandler>)
        })
    }
}

/// [`WebSocketHandler`] as a trait object. The names differ, so that a call is never ambiguous.
pub(crate) trait DynWebSocketHandler: Send {
    fn dyn_open<'a>(&'a mut self, socket: &'a WebSocketSender) -> BoxFuture<'a, Result<(), Error>>;

    fn dyn_message<'a>(
        &'a mut self,
        socket: &'a WebSocketSender,
        message: WebSocketPayload,
    ) -> BoxFuture<'a, Result<(), Error>>;

    fn dyn_close(&mut self, reason: CloseReason) -> BoxFuture<'_, ()>;
}

impl<H: WebSocketHandler> DynWebSocketHandler for H {
    fn dyn_open<'a>(&'a mut self, socket: &'a WebSocketSender) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(self.on_open(socket))
    }

    fn dyn_message<'a>(
        &'a mut self,
        socket: &'a WebSocketSender,
        message: WebSocketPayload,
    ) -> BoxFuture<'a, Result<(), Error>> {
        Box::pin(self.on_message(socket, message))
    }

    fn dyn_close(&mut self, reason: CloseReason) -> BoxFuture<'_, ()> {
        Box::pin(self.on_close(reason))
    }
}
