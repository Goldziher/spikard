//! What the server tells about its requests: spans and metrics.
//!
//! The server emits `tracing` spans and events, and metrics through the `metrics` facade. It installs no subscriber and
//! no recorder; without them, a request costs a check that nobody listens. An application installs its recorder before it
//! builds the router. [`names`] has every name. An application that cannot install a subscriber can ask for the events
//! through [`log_sink`].

pub mod log_sink;
pub(crate) mod metrics;
pub mod names;
pub(crate) mod redact;
pub(crate) mod span;
pub(crate) mod trace_context;

use self::metrics::HttpMetrics;
use self::redact::RecordedHeaders;
use crate::ServerConfig;
use crate::error::ConfigError;
use crate::server::route_table::RouteTable;
use axum::http::Method;
use std::sync::Arc;

/// What step 2 needs to describe a request.
pub(crate) struct Telemetry {
    /// Step 2 also puts it in the extensions of the request, for the steps that count something else
    pub(crate) metrics: Arc<HttpMetrics>,
    pub(crate) recorded_headers: RecordedHeaders,
}

impl Telemetry {
    /// `routes` is the complete table: it bounds the values of the route label.
    ///
    /// # Errors
    ///
    /// Returns the error of [`RecordedHeaders::from_config`].
    pub(crate) fn new(config: &ServerConfig, routes: &RouteTable) -> Result<Self, ConfigError> {
        Ok(Self {
            metrics: Arc::new(HttpMetrics::new(routes)),
            recorded_headers: RecordedHeaders::from_config(&config.recorded_headers)?,
        })
    }
}

/// No routes and no recorded headers.
#[cfg(test)]
impl Default for Telemetry {
    fn default() -> Self {
        Self {
            metrics: Arc::new(HttpMetrics::new(&RouteTable::default())),
            recorded_headers: RecordedHeaders::default(),
        }
    }
}

/// The method as a field or a label. A client can send any token, so an unknown one is [`names::OTHER_METHOD`].
pub(crate) const fn method_name(method: &Method) -> &'static str {
    match *method {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::DELETE => "DELETE",
        Method::CONNECT => "CONNECT",
        Method::OPTIONS => "OPTIONS",
        Method::TRACE => "TRACE",
        Method::PATCH => "PATCH",
        Method::QUERY => "QUERY",
        _ => names::OTHER_METHOD,
    }
}
