//! The settings of routes that send server-sent events.

use crate::connection::buffer_size;
use crate::error::ConfigError;
use crate::server::connection_limit::{ConnectionLimit, DEFAULT_MAX_CONNECTIONS};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const DEFAULT_KEEP_ALIVE_MS: u64 = 15_000;
const DEFAULT_KEEP_ALIVE_TEXT: &str = "keep-alive";
const DEFAULT_BUFFER: u32 = 16;

/// Settings of the routes that send server-sent events.
///
/// `ServerConfig::sse` applies to each route that has no settings of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct SseConfig {
    /// Time without an event in milliseconds after which the server sends a comment, so that a proxy keeps the connection
    /// open. `None` is 15 seconds, `Some(0)` sends none. A comment does not reset `ServerConfig::stream_idle_timeout_ms`.
    pub keep_alive_ms: Option<u64>,
    /// The text of that comment, without a line break. `None` is `keep-alive`.
    pub keep_alive_text: Option<String>,
    /// Events that wait in memory while the client is slow. `None` is 16; `Some(0)` is an error.
    pub buffer: Option<u32>,
    /// Most connections of one route that are open at the same time; one more gets 503. `None` is 10,000, `Some(0)` is
    /// no limit.
    pub max_connections: Option<u32>,
}

spikard_core::name_unknown_fields!(SseConfig);

// ~keep alef reads only literals in `Default`, so the limit is spelled out there and checked against the constant here.
const _: () = assert!(DEFAULT_MAX_CONNECTIONS == 10_000);

impl Default for SseConfig {
    fn default() -> Self {
        Self {
            keep_alive_ms: Some(DEFAULT_KEEP_ALIVE_MS),
            keep_alive_text: Some(DEFAULT_KEEP_ALIVE_TEXT.to_string()),
            buffer: Some(DEFAULT_BUFFER),
            max_connections: Some(10_000),
        }
    }
}

/// The settings of one route in the form that its connections use.
#[derive(Debug)]
pub(super) struct Settings {
    pub(super) connections: ConnectionLimit,
    /// The interval and the text of the comments. `None` sends none.
    pub(super) keep_alive: Option<(Duration, String)>,
    /// Never 0, and never more than a channel can have
    pub(super) buffer: usize,
}

impl SseConfig {
    /// Check the settings. `field` is their path in the messages, for example `sse`.
    pub(crate) fn check(&self, field: &str) -> Result<(), ConfigError> {
        self.resolve(field).map(drop)
    }

    /// Fill in the defaults.
    pub(super) fn resolve(&self, field: &str) -> Result<Settings, ConfigError> {
        let buffer = self.buffer.unwrap_or(DEFAULT_BUFFER);
        if buffer == 0 {
            return Err(ConfigError::InvalidValue {
                field: format!("{field}.buffer"),
                reason: "the buffer needs room for at least one event".to_string(),
            });
        }
        // The encoder of the events panics on a line break. ~keep
        let text = self.keep_alive_text.as_deref().unwrap_or(DEFAULT_KEEP_ALIVE_TEXT);
        if text.contains(['\r', '\n']) {
            return Err(ConfigError::InvalidValue {
                field: format!("{field}.keep_alive_text"),
                reason: "a comment cannot contain a line break".to_string(),
            });
        }
        let keep_alive_ms = self.keep_alive_ms.unwrap_or(DEFAULT_KEEP_ALIVE_MS);
        Ok(Settings {
            connections: ConnectionLimit::new(self.max_connections),
            keep_alive: (keep_alive_ms != 0).then(|| (Duration::from_millis(keep_alive_ms), text.to_string())),
            buffer: buffer_size(buffer),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(config: &SseConfig) -> Settings {
        config.resolve("sse").expect("valid settings")
    }

    #[test]
    fn a_missing_value_is_the_documented_default() {
        let unset = SseConfig {
            keep_alive_ms: None,
            keep_alive_text: None,
            buffer: None,
            max_connections: None,
        };

        for config in [SseConfig::default(), unset] {
            let settings = resolve(&config);
            assert_eq!(
                settings.keep_alive,
                Some((Duration::from_secs(15), "keep-alive".to_string()))
            );
            assert_eq!(settings.buffer, 16);
        }
        let empty: SseConfig = serde_json::from_str("{}").expect("empty settings");
        assert_eq!(empty, SseConfig::default());
    }

    #[test]
    fn zero_turns_the_comments_off() {
        let settings = resolve(&SseConfig {
            keep_alive_ms: Some(0),
            ..SseConfig::default()
        });

        assert_eq!(settings.keep_alive, None);
    }

    #[test]
    fn a_setting_that_no_route_can_use_is_named_with_its_path() {
        let no_buffer = SseConfig {
            buffer: Some(0),
            ..SseConfig::default()
        };
        let text = |text: &str| SseConfig {
            keep_alive_text: Some(text.to_string()),
            ..SseConfig::default()
        };
        let cases = [
            ("routes[/events].sse.buffer", no_buffer),
            ("routes[/events].sse.keep_alive_text", text("a\nb")),
            ("routes[/events].sse.keep_alive_text", text("a\rb")),
        ];

        for (expected, config) in cases {
            let error = config.check("routes[/events].sse").expect_err(expected);

            assert!(error.to_string().starts_with(expected), "{error}");
        }
    }
}
