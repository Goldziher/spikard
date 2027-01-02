//! The application that the routes and the settings of a server build.

use crate::ServerConfig;
use crate::background::BackgroundShutdownError;
use crate::background::{BackgroundHandle, BackgroundRuntime, BackgroundTaskConfig};
use crate::config::ServerLimits;
use crate::error::ConfigError;
#[cfg(feature = "unstable-grpc")]
use crate::grpc::Http2Settings;
use crate::server::ServerState;
use axum::Router as AxumRouter;
use std::sync::Arc;
use tokio::sync::watch;

/// A complete application: every route, inside the whole request pipeline.
///
/// Clones share one application. [`Server::start`](crate::Server::start) serves it; its background tasks end with the
/// first server that stops.
#[derive(Clone)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct AppService {
    router: AxumRouter,
    resources: Arc<AppResources>,
    settings: Arc<ServeSettings>,
}

/// The part of the configuration that the server needs and the router does not.
#[derive(Debug)]
pub struct ServeSettings {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) limits: ServerLimits,
    pub(crate) handle_signals: bool,
    /// `None` when the router was built elsewhere
    pub(crate) route_count: Option<usize>,
    /// `None` when the application has no gRPC service, so that its connections are HTTP/1 only
    #[cfg(feature = "unstable-grpc")]
    pub(crate) http2: Option<Http2Settings>,
}

impl std::fmt::Debug for AppService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppService").finish_non_exhaustive()
    }
}

impl AppService {
    /// `router` holds `resources` in the state of its layers. `route_count` is for the log.
    pub(crate) fn new(
        router: AxumRouter,
        resources: Arc<AppResources>,
        config: &ServerConfig,
        route_count: Option<usize>,
        #[cfg(feature = "unstable-grpc")] http2: Option<Http2Settings>,
    ) -> Self {
        Self {
            router,
            resources,
            settings: Arc::new(ServeSettings {
                host: config.host.clone(),
                port: config.port,
                limits: config.limits(),
                handle_signals: config.handle_signals,
                route_count,
                #[cfg(feature = "unstable-grpc")]
                http2,
            }),
        }
    }

    pub(crate) const fn resources(&self) -> &Arc<AppResources> {
        &self.resources
    }

    pub(crate) const fn settings(&self) -> &Arc<ServeSettings> {
        &self.settings
    }

    /// The application as an axum router.
    ///
    /// Needs the feature `unstable-axum`, which is outside the stability policy.
    ///
    /// A route or a layer that is added to the result is outside the pipeline: it has no authentication, no limits
    /// and no hooks. Register it with the application instead.
    #[cfg(feature = "unstable-axum")]
    pub fn into_router(self) -> AxumRouter {
        self.into_axum()
    }

    pub(crate) fn into_axum(self) -> AxumRouter {
        self.router
    }
}

/// What runs beside the requests of an application, for as long as its router lives.
pub struct AppResources {
    background: Option<BackgroundRuntime>,
    state: watch::Sender<ServerState>,
}

impl AppResources {
    /// Start the background task runtime, if it is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidValue`] when background tasks are enabled outside a Tokio runtime.
    pub(crate) fn start(background_tasks: &BackgroundTaskConfig) -> Result<Self, ConfigError> {
        if !background_tasks.enabled {
            return Ok(Self::new(None));
        }
        let runtime = tokio::runtime::Handle::try_current().map_err(|error| ConfigError::InvalidValue {
            field: "background_tasks.enabled".to_string(),
            reason: format!("the router is built outside a Tokio runtime, so no task can run: {error}"),
        })?;
        let background = BackgroundRuntime::start_on(&runtime, background_tasks.clone());
        Ok(Self::new(Some(background)))
    }

    /// The resources of a router that was built elsewhere: no background tasks.
    #[cfg(feature = "unstable-axum")]
    pub(crate) fn none() -> Self {
        Self::new(None)
    }

    fn new(background: Option<BackgroundRuntime>) -> Self {
        Self {
            background,
            state: watch::Sender::new(ServerState::Starting),
        }
    }

    /// Whether the server of the application accepts connections.
    pub(crate) fn state(&self) -> ServerState {
        *self.state.borrow()
    }

    /// Follows [`state`](Self::state) without keeping the resources alive.
    pub(crate) fn watch_state(&self) -> watch::Receiver<ServerState> {
        self.state.subscribe()
    }

    pub(crate) fn set_state(&self, state: ServerState) {
        self.state.send_replace(state);
    }

    /// Run the queued background tasks to their end.
    ///
    /// # Errors
    ///
    /// Returns an error when they take longer than `BackgroundTaskConfig::drain_timeout_secs`.
    pub(crate) async fn drain(&self) -> Result<(), BackgroundShutdownError> {
        match &self.background {
            Some(background) => background.drain().await,
            None => Ok(()),
        }
    }

    /// Stop the background tasks at once.
    pub(crate) fn abort(&self) {
        if let Some(background) = &self.background {
            background.abort();
        }
    }

    /// The handle for the extensions of a request, when background tasks are enabled.
    pub(crate) fn background_handle(&self) -> Option<BackgroundHandle> {
        self.background.as_ref().map(BackgroundRuntime::handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled() -> BackgroundTaskConfig {
        BackgroundTaskConfig {
            enabled: true,
            ..BackgroundTaskConfig::default()
        }
    }

    #[test]
    fn background_tasks_need_a_runtime() {
        let error = AppResources::start(&enabled())
            .err()
            .expect("there is no Tokio runtime in this test");

        assert!(
            matches!(&error, ConfigError::InvalidValue { field, .. } if field == "background_tasks.enabled"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn a_drain_runs_the_queued_tasks_while_a_handle_exists() {
        let resources = AppResources::start(&enabled()).expect("a runtime");
        let handle = resources.background_handle().expect("background tasks are enabled");
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = Arc::clone(&done);
        handle
            .spawn(move || async move {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                done.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            })
            .expect("the queue has room");

        resources.drain().await.expect("the task fits in the timeout");

        assert!(seen.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_drain_ends_with_its_timeout() {
        let resources = AppResources::start(&BackgroundTaskConfig {
            drain_timeout_secs: 0,
            ..enabled()
        })
        .expect("a runtime");
        let handle = resources.background_handle().expect("background tasks are enabled");
        handle.spawn(std::future::pending).expect("the queue has room");

        assert!(resources.drain().await.is_err());
    }

    #[tokio::test]
    async fn requests_get_a_handle_only_when_background_tasks_are_enabled() {
        let disabled = BackgroundTaskConfig {
            enabled: false,
            ..BackgroundTaskConfig::default()
        };

        let with = AppResources::start(&enabled()).expect("a runtime");
        let without = AppResources::start(&disabled).expect("nothing to start");

        assert!(with.background_handle().is_some());
        assert!(without.background_handle().is_none());
    }
}
