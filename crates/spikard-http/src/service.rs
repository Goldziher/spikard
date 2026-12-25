//! The application that a [`RouterBuilder`](crate::RouterBuilder) builds.

use crate::background::{BackgroundHandle, BackgroundRuntime, BackgroundTaskConfig};
use crate::error::ConfigError;
use axum::Router as AxumRouter;

/// A complete application: every route, inside the whole request pipeline.
///
/// Clones share one application.
#[derive(Clone)]
#[cfg_attr(alef, alef(skip))]
pub struct AppService {
    router: AxumRouter,
}

impl AppService {
    /// `router` holds the [`AppResources`] in the state of its layers.
    pub(crate) const fn new(router: AxumRouter) -> Self {
        Self { router }
    }

    /// The application as an axum router.
    ///
    /// A route or a layer that is added to the result is outside the pipeline: it has no authentication, no limits
    /// and no hooks. Register it with the [`RouterBuilder`](crate::RouterBuilder) instead.
    #[must_use]
    pub fn into_router(self) -> AxumRouter {
        self.router
    }
}

/// What runs beside the requests of an application, for as long as its router lives.
pub(crate) struct AppResources {
    background: Option<BackgroundRuntime>,
}

impl AppResources {
    /// Start the background task runtime, if it is enabled.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidValue`] when background tasks are enabled outside a Tokio runtime.
    pub(crate) fn start(background_tasks: &BackgroundTaskConfig) -> Result<Self, ConfigError> {
        if !background_tasks.enabled {
            return Ok(Self { background: None });
        }
        let runtime = tokio::runtime::Handle::try_current().map_err(|error| ConfigError::InvalidValue {
            field: "background_tasks.enabled".to_string(),
            reason: format!("the router is built outside a Tokio runtime, so no task can run: {error}"),
        })?;
        Ok(Self {
            background: Some(BackgroundRuntime::start_on(&runtime, background_tasks.clone())),
        })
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
