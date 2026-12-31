//! The limits in effect: the documented default for one that is not set, and none for one that is 0.

use super::ServerConfig;
use std::time::Duration;

const DEFAULT_MAX_BODY_SIZE: usize = 1024 * 1024;
const DEFAULT_HEADER_READ_TIMEOUT_MS: u64 = 10_000;
const DEFAULT_RESPONSE_HEADERS_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_STREAM_IDLE_TIMEOUT_MS: u64 = 60_000;
const DEFAULT_SHUTDOWN_TIMEOUT_MS: u64 = 30_000;
/// Twice the default of one WebSocket or SSE route, so that a full one leaves room for other requests (ADR 0043).
const DEFAULT_MAX_CONNECTIONS: u32 = 20_000;
/// With a readiness endpoint, which a load balancer has to see before the server stops accepting
const DEFAULT_STOP_ACCEPT_WINDOW_MS: u64 = 1_000;

// ~keep hyper adds a timeout to the current instant and panics when the sum does not fit, so a longer one is cut to a
// year.
const LONGEST_TIMEOUT: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// The limits of a server. `None` means that there is no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ServerLimits {
    pub(crate) max_body_size: Option<usize>,
    pub(crate) header_read_timeout: Option<Duration>,
    pub(crate) response_headers_timeout: Option<Duration>,
    pub(crate) stream_idle_timeout: Option<Duration>,
    pub(crate) max_connections: Option<u32>,
    pub(crate) shutdown_timeout: Option<Duration>,
    /// Zero when the server stops accepting at once
    pub(crate) stop_accept_window: Duration,
}

impl ServerConfig {
    /// The limits in effect. Every reader of a limit takes it from here.
    pub(crate) fn limits(&self) -> ServerLimits {
        #[cfg(not(target_arch = "wasm32"))]
        let default_window = if self.health.is_some() {
            DEFAULT_STOP_ACCEPT_WINDOW_MS
        } else {
            0
        };
        #[cfg(target_arch = "wasm32")]
        let default_window = 0;
        ServerLimits {
            max_body_size: limit(self.max_body_size, DEFAULT_MAX_BODY_SIZE),
            header_read_timeout: timeout(self.header_read_timeout_ms, DEFAULT_HEADER_READ_TIMEOUT_MS),
            response_headers_timeout: timeout(self.response_headers_timeout_ms, DEFAULT_RESPONSE_HEADERS_TIMEOUT_MS),
            stream_idle_timeout: timeout(self.stream_idle_timeout_ms, DEFAULT_STREAM_IDLE_TIMEOUT_MS),
            max_connections: limit(self.max_connections, DEFAULT_MAX_CONNECTIONS),
            shutdown_timeout: timeout(self.shutdown_timeout_ms, DEFAULT_SHUTDOWN_TIMEOUT_MS),
            stop_accept_window: duration(self.stop_accept_window_ms.unwrap_or(default_window)),
        }
    }
}

fn limit<T: Copy + PartialEq + From<u8>>(configured: Option<T>, default: T) -> Option<T> {
    Some(configured.unwrap_or(default)).filter(|limit| *limit != T::from(0))
}

fn timeout(configured_ms: Option<u64>, default_ms: u64) -> Option<Duration> {
    limit(configured_ms, default_ms).map(duration)
}

fn duration(millis: u64) -> Duration {
    Duration::from_millis(millis).min(LONGEST_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_every_limit(value: Option<u64>, base: ServerConfig) -> ServerConfig {
        ServerConfig {
            header_read_timeout_ms: value,
            response_headers_timeout_ms: value,
            stream_idle_timeout_ms: value,
            shutdown_timeout_ms: value,
            stop_accept_window_ms: value,
            ..base
        }
    }

    #[test]
    fn a_limit_that_is_not_set_has_the_documented_default() {
        let unset = ServerConfig {
            max_body_size: None,
            max_connections: None,
            ..with_every_limit(None, ServerConfig::default())
        };

        let limits = unset.limits();

        assert_eq!(limits, ServerConfig::default().limits());
        assert_eq!(
            limits,
            ServerLimits {
                max_body_size: Some(1_048_576),
                header_read_timeout: Some(Duration::from_secs(10)),
                response_headers_timeout: Some(Duration::from_secs(30)),
                stream_idle_timeout: Some(Duration::from_secs(60)),
                max_connections: Some(20_000),
                shutdown_timeout: Some(Duration::from_secs(30)),
                stop_accept_window: Duration::ZERO,
            }
        );
    }

    #[test]
    fn zero_turns_a_limit_off() {
        let off = ServerConfig {
            max_body_size: Some(0),
            max_connections: Some(0),
            ..with_every_limit(Some(0), ServerConfig::default())
        };

        assert_eq!(
            off.limits(),
            ServerLimits {
                max_body_size: None,
                header_read_timeout: None,
                response_headers_timeout: None,
                stream_idle_timeout: None,
                max_connections: None,
                shutdown_timeout: None,
                stop_accept_window: Duration::ZERO,
            }
        );
    }

    #[test]
    fn a_readiness_endpoint_has_time_to_be_noticed() {
        let window = |stop_accept_window_ms| {
            let config = ServerConfig {
                health: Some(crate::HealthConfig::default()),
                stop_accept_window_ms,
                ..ServerConfig::default()
            };
            config.limits().stop_accept_window
        };

        assert_eq!(window(None), Duration::from_secs(1));
        assert_eq!(window(Some(0)), Duration::ZERO);
        assert_eq!(window(Some(50)), Duration::from_millis(50));
    }

    #[test]
    fn a_timeout_that_an_instant_cannot_hold_is_cut() {
        let limits = with_every_limit(Some(u64::MAX), ServerConfig::default()).limits();

        for timeout in [
            limits.header_read_timeout,
            limits.response_headers_timeout,
            limits.stream_idle_timeout,
            limits.shutdown_timeout,
            Some(limits.stop_accept_window),
        ] {
            assert_eq!(timeout, Some(LONGEST_TIMEOUT));
        }
    }
}
