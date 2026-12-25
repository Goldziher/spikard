//! The endpoints that tell an orchestrator whether the server lives and whether it takes requests.

use crate::error::{ConfigError, Error};
use axum::routing::MethodRouter;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::future::Future;
use std::sync::Arc;

/// Settings of the liveness and the readiness endpoint
///
/// Both answer `GET` without credentials. An orchestrator asks the first one whether to restart the server, and the second
/// one whether to send it requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HealthConfig {
    /// Path that answers 200 for as long as the server runs (default: `/livez`)
    pub liveness_path: String,
    /// Path that answers 200 when the server takes requests, and 503 before that, after the server was told to stop and
    /// when a readiness check fails (default: `/readyz`)
    pub readiness_path: String,
    /// Milliseconds that a readiness check may take (default: 2000). A slower one counts as failed. 0 turns the limit off
    pub check_timeout_ms: Option<u64>,
}

impl Default for HealthConfig {
    fn default() -> Self {
        Self {
            liveness_path: "/livez".to_string(),
            readiness_path: "/readyz".to_string(),
            check_timeout_ms: Some(2_000),
        }
    }
}

impl HealthConfig {
    /// Check the paths. `field` is the path of the setting.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidValue`] for a path that does not start with `/`, that is `/` or has a parameter,
    /// and for two equal paths.
    pub(crate) fn check(&self, field: &str) -> Result<(), ConfigError> {
        let invalid = |setting: &str, reason: String| ConfigError::InvalidValue {
            field: format!("{field}.{setting}"),
            reason,
        };
        for (setting, path) in [
            ("liveness_path", &self.liveness_path),
            ("readiness_path", &self.readiness_path),
        ] {
            if !path.starts_with('/') || path.len() == 1 || path.contains(['{', '}', '?', '#']) {
                return Err(invalid(
                    setting,
                    format!("{path:?} is not a path such as `/livez`, without parameters"),
                ));
            }
        }
        if self.liveness_path == self.readiness_path {
            return Err(invalid(
                "readiness_path",
                format!("{:?} is the path of the liveness endpoint too", self.readiness_path),
            ));
        }
        Ok(())
    }
}

/// Decides whether the server can do its work, for example whether it reaches its database.
///
/// An async function or closure without arguments that returns `Result<(), Error>` is a check.
#[cfg_attr(alef, alef(skip))]
pub trait ReadinessCheck: Send + Sync + 'static {
    /// Return an error when the server must not get requests. The client learns the name of the check only; the error
    /// stays on the server.
    fn check(&self) -> impl Future<Output = Result<(), Error>> + Send;
}

impl<F, Fut> ReadinessCheck for F
where
    F: Fn() -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), Error>> + Send,
{
    fn check(&self) -> impl Future<Output = Result<(), Error>> + Send {
        self()
    }
}

/// [`ReadinessCheck`] as a trait object.
pub(crate) trait DynReadinessCheck: Send + Sync {
    #[allow(dead_code, reason = "the readiness endpoint does not run the checks yet")]
    fn dyn_check(&self) -> BoxFuture<'_, Result<(), Error>>;
}

impl<C: ReadinessCheck> DynReadinessCheck for C {
    fn dyn_check(&self) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(self.check())
    }
}

/// A check with the name that the problem document of a failed readiness probe shows.
#[derive(Clone)]
pub(crate) struct NamedCheck {
    name: Arc<str>,
    #[allow(dead_code, reason = "the readiness endpoint does not run the checks yet")]
    check: Arc<dyn DynReadinessCheck>,
}

impl NamedCheck {
    pub(crate) fn new(name: impl Into<String>, check: impl ReadinessCheck) -> Self {
        let name: String = name.into();
        Self {
            name: name.into(),
            check: Arc::new(check),
        }
    }
}

impl fmt::Debug for NamedCheck {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NamedCheck")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// The path and the service of the liveness and of the readiness endpoint.
///
/// The readiness endpoint reads the state of the server with
/// [`ServingState::of`](crate::server::shutdown::ServingState::of).
pub(crate) fn endpoints(_config: &HealthConfig, _checks: Vec<NamedCheck>) -> [(String, MethodRouter); 2] {
    todo!("answer the liveness and the readiness probes")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_paths(liveness: &str, readiness: &str) -> HealthConfig {
        HealthConfig {
            liveness_path: liveness.to_string(),
            readiness_path: readiness.to_string(),
            ..HealthConfig::default()
        }
    }

    #[test]
    fn the_default_paths_are_valid() {
        assert!(HealthConfig::default().check("health").is_ok());
        assert!(with_paths("/internal/live", "/internal/ready").check("health").is_ok());
    }

    #[test]
    fn a_path_has_to_be_absolute_and_fixed() {
        for path in ["", "/", "livez", "/{name}", "/livez?full"] {
            for (setting, config) in [
                ("health.liveness_path", with_paths(path, "/readyz")),
                ("health.readiness_path", with_paths("/livez", path)),
            ] {
                let error = config.check("health").expect_err(path);

                assert!(
                    matches!(&error, ConfigError::InvalidValue { field, .. } if field == setting),
                    "{path:?}: {error}"
                );
            }
        }
    }

    #[test]
    fn the_paths_have_to_differ() {
        let error = with_paths("/health", "/health").check("health").expect_err("one path");

        assert!(
            matches!(&error, ConfigError::InvalidValue { field, .. } if field == "health.readiness_path"),
            "{error}"
        );
    }

    #[test]
    fn missing_settings_have_their_default() {
        let config: HealthConfig =
            serde_json::from_value(serde_json::json!({"readiness_path": "/ready"})).expect("valid settings");

        assert_eq!(config, with_paths("/livez", "/ready"));
    }
}
