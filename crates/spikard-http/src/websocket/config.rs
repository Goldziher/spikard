//! The settings of WebSocket routes.

use crate::connection::buffer_size;
use crate::error::ConfigError;
use crate::server::connection_limit::{ConnectionLimit, DEFAULT_MAX_CONNECTIONS};
use crate::server::origin::OriginPolicy;
use serde::{Deserialize, Serialize};
use spikard_core::CorsConfig;
use std::time::Duration;

const DEFAULT_MAX_FRAME_SIZE: u32 = 64 * 1024;
const DEFAULT_MAX_MESSAGE_SIZE: u32 = 1024 * 1024;
// ~keep alef reads only literals in `Default`, so they are spelled out there and checked against the constants here.
const _: () = assert!(DEFAULT_MAX_FRAME_SIZE == 65_536 && DEFAULT_MAX_MESSAGE_SIZE == 1_048_576);
const _: () = assert!(DEFAULT_MAX_CONNECTIONS == 10_000);
const DEFAULT_SEND_BUFFER: u32 = 64;
const DEFAULT_PING_INTERVAL_MS: u64 = 30_000;

/// Settings of the WebSocket routes.
///
/// `ServerConfig::websocket` applies to each route that has no settings of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self", default, deny_unknown_fields)]
pub struct WebSocketConfig {
    /// Largest frame from a client in bytes; a larger one closes the connection with code 1009. `None` is 64 KiB,
    /// `Some(0)` is no limit.
    pub max_frame_size: Option<u32>,
    /// Largest message from a client in bytes; a larger one closes the connection with code 1009. `None` is 1 MiB,
    /// `Some(0)` is no limit.
    pub max_message_size: Option<u32>,
    /// Messages to a client that wait in memory while the client is slow. `None` is 64; `Some(0)` is an error.
    pub send_buffer: Option<u32>,
    /// Time between two pings to a client in milliseconds. `None` is 30 seconds, `Some(0)` sends none. A ping and its
    /// answer do not reset `ServerConfig::stream_idle_timeout_ms`.
    pub ping_interval_ms: Option<u64>,
    /// Most connections of one route that are open at the same time; one more gets 503. `None` is 10,000, `Some(0)` is
    /// no limit.
    pub max_connections: Option<u32>,
    /// Origins of the pages that may connect, for example `https://app.example.com`; `*` accepts every page. Any
    /// other page gets 403. `None` is the CORS policy, or the same origin if there is none. A client that sends no
    /// `Origin` header, which is any client but a browser, is always accepted.
    pub allowed_origins: Option<Vec<String>>,
    /// Subprotocols that the server speaks, the preferred one first. A client that offers none of them is still
    /// accepted, without a subprotocol.
    pub subprotocols: Vec<String>,
}

spikard_core::name_unknown_fields!(WebSocketConfig);

impl Default for WebSocketConfig {
    fn default() -> Self {
        Self {
            max_frame_size: Some(65_536),
            max_message_size: Some(1_048_576),
            send_buffer: Some(DEFAULT_SEND_BUFFER),
            ping_interval_ms: Some(DEFAULT_PING_INTERVAL_MS),
            max_connections: Some(10_000),
            allowed_origins: None,
            subprotocols: Vec::new(),
        }
    }
}

/// The settings of one route in the form that its connections use.
#[derive(Debug)]
pub(super) struct Settings {
    pub(super) origins: OriginPolicy,
    pub(super) connections: ConnectionLimit,
    pub(super) max_frame_size: usize,
    pub(super) max_message_size: usize,
    /// Never 0, and never more than a channel can have
    pub(super) send_buffer: usize,
    /// `None` sends no pings
    pub(super) ping_interval: Option<Duration>,
    pub(super) subprotocols: Vec<String>,
}

impl WebSocketConfig {
    /// Check the settings. `field` is their path in the messages, for example `websocket`.
    pub(crate) fn check(&self, field: &str) -> Result<(), ConfigError> {
        self.resolve(field, None).map(drop)
    }

    /// Fill in the defaults. The `Origin` check uses `cors` when the settings list no origins.
    pub(super) fn resolve(&self, field: &str, cors: Option<&CorsConfig>) -> Result<Settings, ConfigError> {
        let send_buffer = self.send_buffer.unwrap_or(DEFAULT_SEND_BUFFER);
        if send_buffer == 0 {
            return Err(ConfigError::InvalidValue {
                field: format!("{field}.send_buffer"),
                reason: "the buffer needs room for at least one message".to_string(),
            });
        }
        if let Some(name) = self.subprotocols.iter().find(|name| !is_token(name)) {
            return Err(ConfigError::InvalidValue {
                field: format!("{field}.subprotocols"),
                reason: format!("{name:?} is not a valid subprotocol name"),
            });
        }
        let origins = OriginPolicy::resolve(
            &format!("{field}.allowed_origins"),
            self.allowed_origins.as_deref(),
            cors,
        )?;
        let ping_interval_ms = self.ping_interval_ms.unwrap_or(DEFAULT_PING_INTERVAL_MS);
        Ok(Settings {
            origins,
            connections: ConnectionLimit::new(self.max_connections),
            max_frame_size: size_limit(self.max_frame_size, DEFAULT_MAX_FRAME_SIZE),
            max_message_size: size_limit(self.max_message_size, DEFAULT_MAX_MESSAGE_SIZE),
            send_buffer: buffer_size(send_buffer),
            ping_interval: (ping_interval_ms != 0).then(|| Duration::from_millis(ping_interval_ms)),
            subprotocols: self.subprotocols.clone(),
        })
    }
}

fn size_limit(configured: Option<u32>, default: u32) -> usize {
    match configured.unwrap_or(default) {
        0 => usize::MAX,
        limit => usize::try_from(limit).unwrap_or(usize::MAX),
    }
}

/// Whether `name` is a `token` of RFC 9110, which RFC 6455 requires for a subprotocol.
fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(config: &WebSocketConfig) -> Settings {
        config.resolve("websocket", None).expect("valid settings")
    }

    #[test]
    fn a_missing_value_is_the_documented_default() {
        let unset = WebSocketConfig {
            max_frame_size: None,
            max_message_size: None,
            send_buffer: None,
            ping_interval_ms: None,
            max_connections: None,
            ..WebSocketConfig::default()
        };

        for config in [WebSocketConfig::default(), unset] {
            let settings = resolve(&config);
            assert_eq!(settings.max_frame_size, 65_536);
            assert_eq!(settings.max_message_size, 1_048_576);
            assert_eq!(settings.send_buffer, 64);
            assert_eq!(settings.ping_interval, Some(Duration::from_secs(30)));
        }
        let empty: WebSocketConfig = serde_json::from_str("{}").expect("empty settings");
        assert_eq!(empty, WebSocketConfig::default());
    }

    #[test]
    fn zero_turns_a_limit_and_the_pings_off() {
        let settings = resolve(&WebSocketConfig {
            max_frame_size: Some(0),
            max_message_size: Some(0),
            ping_interval_ms: Some(0),
            ..WebSocketConfig::default()
        });

        assert_eq!(settings.max_frame_size, usize::MAX);
        assert_eq!(settings.max_message_size, usize::MAX);
        assert_eq!(settings.ping_interval, None);
    }

    #[test]
    fn a_setting_that_no_route_can_use_is_named_with_its_path() {
        let cases = [
            (
                "routes[/ws].websocket.send_buffer",
                WebSocketConfig {
                    send_buffer: Some(0),
                    ..WebSocketConfig::default()
                },
            ),
            (
                "routes[/ws].websocket.subprotocols",
                WebSocketConfig {
                    subprotocols: vec!["chat".to_string(), "chat, v2".to_string()],
                    ..WebSocketConfig::default()
                },
            ),
            (
                "routes[/ws].websocket.allowed_origins",
                WebSocketConfig {
                    allowed_origins: Some(vec!["https://example.com/path".to_string()]),
                    ..WebSocketConfig::default()
                },
            ),
        ];

        for (expected, config) in cases {
            let error = config.check("routes[/ws].websocket").expect_err(expected);

            assert!(error.to_string().starts_with(expected), "{error}");
        }
    }

    #[test]
    fn a_subprotocol_name_is_a_token() {
        for name in ["chat", "graphql-transport-ws", "v1.json+x"] {
            assert!(is_token(name), "{name}");
        }
        for name in ["", "a b", "a,b", "caf\u{e9}", "a\r\n"] {
            assert!(!is_token(name), "{name:?}");
        }
    }
}
