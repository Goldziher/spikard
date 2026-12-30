//! The endpoints that tell an orchestrator whether the server lives and whether it takes requests.

use crate::error::{ConfigError, Error, FailureInfo};
use crate::response::into_axum;
use crate::server::layers::RequestIdCell;
use crate::server::layers::shield::shield_task;
use crate::server::shutdown::{ServerState, ServingState};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Extensions, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use futures::future::{BoxFuture, join_all};
use serde::{Deserialize, Serialize};
use spikard_core::{ProblemCode, ProblemDetails, ProblemFieldError};
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::timeout;

const DEFAULT_CHECK_TIMEOUT_MS: u64 = 2_000;

/// An old answer is wrong as soon as the state of the server changes.
const NO_STORE: &str = "no-store";

/// Settings of the liveness and the readiness endpoint
///
/// Both answer `GET` without credentials. An orchestrator asks the first one whether to restart the server, and the second
/// one whether to send it requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct HealthConfig {
    /// Path that answers 200 for as long as the server runs (default: `/livez`)
    pub liveness_path: String,
    /// Path that answers 200 when the server takes requests, and 503 before that, after the server was told to stop and
    /// when a readiness check fails (default: `/readyz`)
    pub readiness_path: String,
    /// Milliseconds that a readiness check may take (default: 2000). A slower one counts as failed. 0 turns the limit off
    pub check_timeout_ms: Option<u64>,
}

spikard_core::name_unknown_fields!(HealthConfig);

impl Default for HealthConfig {
    fn default() -> Self {
        Self {
            liveness_path: "/livez".to_string(),
            readiness_path: "/readyz".to_string(),
            check_timeout_ms: Some(DEFAULT_CHECK_TIMEOUT_MS),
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

    /// `None` when a check may take as long as it wants.
    fn check_timeout(&self) -> Option<Duration> {
        let millis = self.check_timeout_ms.unwrap_or(DEFAULT_CHECK_TIMEOUT_MS);
        (millis != 0).then(|| Duration::from_millis(millis))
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

    /// Whether the check passed within `limit`. The log gets the reason of a failure, and the client never does.
    async fn passes(&self, limit: Option<Duration>) -> bool {
        // ~keep The call is inside the block, because a closure can panic before it returns its future.
        let check = shield_task(async { self.check.dyn_check().await });
        let outcome = match limit {
            Some(limit) => timeout(limit, check).await,
            None => Ok(check.await),
        };
        match outcome {
            Ok(Some(Ok(()))) => true,
            Ok(Some(Err(error))) => {
                tracing::warn!(
                    check = &*self.name,
                    error = %error,
                    source = std::error::Error::source(&error).map(tracing::field::display),
                    "a readiness check failed"
                );
                false
            }
            Ok(None) => {
                tracing::warn!(check = &*self.name, "a readiness check panicked");
                false
            }
            Err(_) => {
                tracing::warn!(check = &*self.name, ?limit, "a readiness check took too long");
                false
            }
        }
    }

    fn failure(&self) -> ProblemFieldError {
        ProblemFieldError {
            error_type: "readiness_check_failed".to_string(),
            loc: vec!["readiness".to_string(), self.name.to_string()],
            msg: "The readiness check failed".to_string(),
            ..ProblemFieldError::default()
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
pub(crate) fn endpoints(config: &HealthConfig, checks: Vec<NamedCheck>) -> [(String, MethodRouter); 2] {
    let checks: Arc<[NamedCheck]> = checks.into();
    let limit = config.check_timeout();
    let liveness = get(|| async { healthy() });
    let readiness =
        get(move |extensions: Extensions| async move { answer_readiness(&extensions, &checks, limit).await });
    [
        (config.liveness_path.clone(), liveness),
        (config.readiness_path.clone(), readiness),
    ]
}

/// Answer 200 when the server is ready and every check passes. The checks run at the same time.
async fn answer_readiness(extensions: &Extensions, checks: &[NamedCheck], limit: Option<Duration>) -> Response {
    if let Some(reason) = not_serving(ServingState::of(extensions)) {
        return not_ready(extensions, reason, Vec::new());
    }

    let passed = join_all(checks.iter().map(|check| check.passes(limit))).await;

    // ~keep The server can be told to stop while the checks run.
    if let Some(reason) = not_serving(ServingState::of(extensions)) {
        return not_ready(extensions, reason, Vec::new());
    }
    let failures: Vec<_> = checks
        .iter()
        .zip(passed)
        .filter(|(_, passed)| !passed)
        .map(|(check, _)| check.failure())
        .collect();
    if failures.is_empty() {
        healthy()
    } else {
        not_ready(extensions, "A readiness check failed", failures)
    }
}

/// Why the server must not get requests in this state.
const fn not_serving(state: ServerState) -> Option<&'static str> {
    match state {
        ServerState::Starting => Some("The server is starting"),
        ServerState::Ready => None,
        ServerState::Stopping => Some("The server is stopping"),
    }
}

fn healthy() -> Response {
    let headers = [
        (CONTENT_TYPE, HeaderValue::from_static("application/json")),
        (CACHE_CONTROL, HeaderValue::from_static(NO_STORE)),
    ];
    (headers, r#"{"status":"ok"}"#).into_response()
}

/// The 503 of the readiness endpoint. It is not logged as a failure of the server, because a server that stops gives it
/// to every probe.
fn not_ready(extensions: &Extensions, reason: &str, failures: Vec<ProblemFieldError>) -> Response {
    let mut problem = ProblemDetails::from_code(ProblemCode::ServiceUnavailable)
        .with_detail(reason)
        .with_errors(failures);
    if let Some(id) = extensions.get::<RequestIdCell>().and_then(|cell| cell.0.get()) {
        problem = problem.with_request_id(id);
    }
    // ~keep Every other kind of error loses the names of the checks when `ServerConfig::expose_error_details` is on.
    let error = Error::from(problem);
    let mut response = into_axum(error.to_response());
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
    response.extensions_mut().insert(FailureInfo(Arc::new(error)));
    response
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

    #[test]
    fn a_check_has_a_time_limit_unless_it_is_0() {
        let limit = |check_timeout_ms| {
            let config = HealthConfig {
                check_timeout_ms,
                ..HealthConfig::default()
            };
            config.check_timeout()
        };

        assert_eq!(limit(None), Some(Duration::from_secs(2)));
        assert_eq!(limit(Some(50)), Some(Duration::from_millis(50)));
        assert_eq!(limit(Some(0)), None);
    }

    /// No request can arrive before the server is ready, so only this test sees the first state.
    #[test]
    fn only_a_ready_server_takes_requests() {
        assert!(not_serving(ServerState::Starting).is_some());
        assert!(not_serving(ServerState::Ready).is_none());
        assert!(not_serving(ServerState::Stopping).is_some());
    }
}
