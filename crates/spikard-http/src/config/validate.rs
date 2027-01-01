//! The settings that no server can use.

use super::ServerConfig;
#[cfg(not(target_arch = "wasm32"))]
use crate::BackgroundTaskConfig;
use crate::auth::ApiKeyVerifier;
use crate::auth::jwt::JwtVerifier;
#[cfg(not(target_arch = "wasm32"))]
use crate::rate_limiter::RateLimiter;
#[cfg(not(target_arch = "wasm32"))]
use crate::server::{client_address::TrustedProxies, layers::compression, security_headers::SecurityHeaders};
#[cfg(not(target_arch = "wasm32"))]
use crate::telemetry::redact::RecordedHeaders;
use crate::{ConfigError, Route};
#[cfg(not(target_arch = "wasm32"))]
use tokio::sync::Semaphore;

impl ServerConfig {
    /// Check the settings of the server without starting it.
    ///
    /// [`RouterBuilder::build`](crate::RouterBuilder::build) calls it first. It also checks what only the routes can
    /// show, such as an entry of `public_routes` that matches none.
    ///
    /// # Errors
    ///
    /// Returns the first setting that the server cannot use, with what to change.
    pub fn validate(&self) -> Result<(), ConfigError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            SecurityHeaders::try_from(&self.security_headers)?;
            TrustedProxies::from_config("trusted_proxies", &self.trusted_proxies)?;
            if let Some(config) = &self.compression {
                compression::check("compression", config)?;
            }
            if let Some(config) = &self.rate_limit {
                RateLimiter::from_config("rate_limit", config)?;
            }
            check_background_tasks(&self.background_tasks)?;
            self.websocket.check("websocket")?;
            self.sse.check("sse")?;
            if let Some(config) = &self.health {
                config.check("health")?;
            }
            let recorded_headers = RecordedHeaders::from_config(&self.recorded_headers)?;
            if let Some(config) = &self.api_key_auth {
                recorded_headers.refuse_api_key(config.effective_header_name(), "server.api_key_auth")?;
            }
        }
        if let Some(config) = &self.jwt_auth {
            JwtVerifier::from_config("server.jwt_auth", config)?;
        }
        if let Some(config) = &self.api_key_auth {
            ApiKeyVerifier::new("server.api_key_auth", config)?;
        }
        Ok(())
    }

    /// Check what a route asks for against the settings of the server.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::ForbiddenCorsPolicy`] for credentials together with any origin, and
    /// [`ConfigError::UndefinedAuthScheme`] for `authorization` when neither the route nor the server has a `jwt_auth`
    /// that could give it claims. Returns [`ConfigError::InvalidValue`] when `recorded_headers` has the header with
    /// the API key of the route.
    pub(crate) fn validate_route(&self, route: &Route) -> Result<(), ConfigError> {
        let label = format!("{} {}", route.method, route.path);
        if let Some(cors) = &route.cors
            && cors.allow_credentials == Some(true)
            && cors.allowed_origins.iter().any(|origin| origin == "*")
        {
            return Err(ConfigError::ForbiddenCorsPolicy {
                field: format!("routes[{label}].cors"),
            });
        }
        if route.authorization.is_some() && route.jwt_auth.is_none() && self.jwt_auth.is_none() {
            return Err(ConfigError::UndefinedAuthScheme {
                route: label,
                scheme: "jwt_auth".to_string(),
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(config) = &route.api_key_auth {
            RecordedHeaders::from_config(&self.recorded_headers)?
                .refuse_api_key(config.effective_header_name(), &format!("routes[{label}].api_key_auth"))?;
        }
        Ok(())
    }

    /// Check that the settings leave each field in `unsupported` at its default, because `runtime` ignores it.
    ///
    /// A binding calls it before it starts a server on a runtime that cannot do everything. A limit that is `None` has
    /// its default, and one without a default is off at 0, as [`ServerConfig`] says.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::UnsupportedField`] with the first field that has another value, and
    /// [`ConfigError::InvalidValue`] for a name that is no field.
    #[doc(hidden)]
    #[cfg_attr(alef, alef(skip))]
    pub fn validate_for_runtime(&self, runtime: &str, unsupported: &[&str]) -> Result<(), ConfigError> {
        let not_readable = |field: &str, reason: String| ConfigError::InvalidValue {
            field: field.to_string(),
            reason,
        };
        let read =
            |config: &Self| serde_json::to_value(config).map_err(|error| not_readable("server", error.to_string()));
        let (configured, defaults) = (read(self)?, read(&Self::default())?);

        for &field in unsupported {
            let (Some(value), Some(default)) = (configured.get(field), defaults.get(field)) else {
                return Err(not_readable(field, "is not a setting of the server".to_string()));
            };
            let is_off = default.is_null() && value.as_u64() == Some(0);
            if value != default && !value.is_null() && !is_off {
                return Err(ConfigError::UnsupportedField {
                    field: field.to_string(),
                    runtime: runtime.to_string(),
                });
            }
        }
        Ok(())
    }

    /// Log a warning for each setting that must not reach production.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn log_warnings(&self) {
        if self.development {
            tracing::warn!("the server uses the settings for development; do not let others reach it");
        }
        if self.expose_error_details {
            tracing::warn!("the server sends the cause of a failure to the client; turn `expose_error_details` off");
        }
    }
}

/// Check the sizes, which count only when background tasks are on.
#[cfg(not(target_arch = "wasm32"))]
fn check_background_tasks(config: &BackgroundTaskConfig) -> Result<(), ConfigError> {
    if !config.enabled {
        return Ok(());
    }
    // ~keep The queue of tokio panics for a size outside this range.
    for (setting, value) in [
        ("max_queue_size", config.max_queue_size),
        ("max_concurrent_tasks", config.max_concurrent_tasks),
    ] {
        if !(1..=Semaphore::MAX_PERMITS).contains(&value) {
            return Err(ConfigError::InvalidValue {
                field: format!("background_tasks.{setting}"),
                reason: format!("{value} is not between 1 and {}", Semaphore::MAX_PERMITS),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ApiKeyConfig, AuthorizationConfig, CompressionConfig, CorsConfig, HealthConfig, JwtConfig, RateLimitConfig,
        SecurityHeadersConfig, SseConfig, WebSocketConfig,
    };

    const SECRET: &str = "a-test-secret-that-has-32-bytes!";

    #[test]
    fn the_presets_are_valid() {
        for config in [ServerConfig::default(), ServerConfig::development()] {
            assert!(config.validate().is_ok(), "{config:?}");
        }
    }

    fn with_background_tasks(config: &BackgroundTaskConfig) -> ServerConfig {
        ServerConfig {
            background_tasks: BackgroundTaskConfig {
                enabled: true,
                ..config.clone()
            },
            ..ServerConfig::default()
        }
    }

    #[test]
    fn background_tasks_need_sizes_that_the_queue_can_have() {
        for value in [0, usize::MAX] {
            let queue = BackgroundTaskConfig {
                max_queue_size: value,
                ..BackgroundTaskConfig::default()
            };
            let concurrency = BackgroundTaskConfig {
                max_concurrent_tasks: value,
                ..BackgroundTaskConfig::default()
            };
            for (name, config) in [("max_queue_size", queue), ("max_concurrent_tasks", concurrency)] {
                let error = with_background_tasks(&config).validate().expect_err(name);

                assert!(
                    matches!(&error, ConfigError::InvalidValue { field, .. } if *field == format!("background_tasks.{name}")),
                    "{error}"
                );
            }
        }
    }

    #[test]
    fn the_sizes_of_background_tasks_do_not_count_when_they_are_off() {
        let config = ServerConfig {
            background_tasks: BackgroundTaskConfig {
                enabled: false,
                max_queue_size: 0,
                max_concurrent_tasks: 0,
                ..BackgroundTaskConfig::default()
            },
            ..ServerConfig::default()
        };

        assert!(config.validate().is_ok());
        assert!(
            with_background_tasks(&BackgroundTaskConfig::default())
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn each_part_of_the_configuration_is_checked() {
        let cases = [
            (
                "security_headers",
                ServerConfig {
                    security_headers: SecurityHeadersConfig {
                        frame_ancestors: vec!["https://example.com; script-src *".to_string()],
                        ..SecurityHeadersConfig::default()
                    },
                    ..ServerConfig::default()
                },
            ),
            (
                "trusted_proxies",
                ServerConfig {
                    trusted_proxies: vec!["proxy".to_string()],
                    ..ServerConfig::default()
                },
            ),
            (
                "compression",
                ServerConfig {
                    compression: Some(CompressionConfig {
                        quality: 12,
                        ..CompressionConfig::default()
                    }),
                    ..ServerConfig::default()
                },
            ),
            (
                "rate_limit",
                ServerConfig {
                    rate_limit: Some(RateLimitConfig {
                        requests: 0,
                        ..RateLimitConfig::default()
                    }),
                    ..ServerConfig::default()
                },
            ),
            (
                "health.liveness_path",
                ServerConfig {
                    health: Some(HealthConfig {
                        liveness_path: "livez".to_string(),
                        ..HealthConfig::default()
                    }),
                    ..ServerConfig::default()
                },
            ),
            (
                "server.jwt_auth",
                ServerConfig {
                    jwt_auth: Some(crate::JwtConfig::default()),
                    ..ServerConfig::default()
                },
            ),
            (
                "server.api_key_auth",
                ServerConfig {
                    api_key_auth: Some(ApiKeyConfig::default()),
                    ..ServerConfig::default()
                },
            ),
        ];

        for (field, config) in cases {
            let error = config.validate().expect_err(field);

            assert!(error.to_string().starts_with(field), "{field}: {error}");
        }
    }

    #[test]
    fn the_settings_of_connection_routes_are_checked() {
        let cases = [
            (
                "websocket.send_buffer",
                ServerConfig {
                    websocket: WebSocketConfig {
                        send_buffer: Some(0),
                        ..WebSocketConfig::default()
                    },
                    ..ServerConfig::default()
                },
            ),
            (
                "sse.buffer",
                ServerConfig {
                    sse: SseConfig {
                        buffer: Some(0),
                        ..SseConfig::default()
                    },
                    ..ServerConfig::default()
                },
            ),
        ];

        for (field, config) in cases {
            let error = config.validate().expect_err(field);

            assert!(error.to_string().starts_with(field), "{field}: {error}");
        }
    }

    fn with_cors(origins: &[&str], allow_credentials: Option<bool>) -> Route {
        Route {
            path: "/orders".to_string(),
            cors: Some(CorsConfig {
                allowed_origins: origins.iter().map(ToString::to_string).collect(),
                allow_credentials,
                ..CorsConfig::default()
            }),
            ..Route::default()
        }
    }

    #[test]
    fn credentials_need_a_list_of_origins() {
        let server = ServerConfig::default();

        for route in [
            with_cors(&["*"], None),
            with_cors(&["*"], Some(false)),
            with_cors(&["https://app.example.com"], Some(true)),
        ] {
            assert!(server.validate_route(&route).is_ok(), "{:?}", route.cors);
        }
        let error = server
            .validate_route(&with_cors(&["https://app.example.com", "*"], Some(true)))
            .expect_err("any origin with credentials");
        assert!(
            matches!(&error, ConfigError::ForbiddenCorsPolicy { field } if field == "routes[GET /orders].cors"),
            "{error}"
        );
    }

    #[test]
    fn a_header_with_credentials_is_not_recorded() {
        let with = |names: &[&str], api_key_auth| ServerConfig {
            recorded_headers: names.iter().map(ToString::to_string).collect(),
            api_key_auth,
            ..ServerConfig::default()
        };
        let api_key = || ApiKeyConfig::from_keys(["key"]).with_header_name("X-Shop-Key");
        let route = Route {
            path: "/orders".to_string(),
            api_key_auth: Some(api_key()),
            ..Route::default()
        };

        assert!(with(&[], None).validate().is_ok());
        assert!(with(&["x-shop-key"], None).validate().is_ok());
        for config in [with(&["Authorization"], None), with(&["x-shop-key"], Some(api_key()))] {
            let error = config.validate().expect_err("a header with credentials");
            assert!(error.to_string().starts_with("recorded_headers"), "{error}");
        }

        assert!(ServerConfig::default().validate_route(&route).is_ok());
        let error = with(&["x-shop-key"], None)
            .validate_route(&route)
            .expect_err("the key of the route");
        assert!(
            error.to_string().contains("routes[GET /orders].api_key_auth"),
            "{error}"
        );
    }

    #[test]
    fn authorization_needs_the_tokens_of_the_route_or_of_the_server() {
        let authorized = Route {
            path: "/orders".to_string(),
            authorization: Some(AuthorizationConfig::default()),
            ..Route::default()
        };
        let with_token = Route {
            jwt_auth: Some(JwtConfig::from_secret(SECRET)),
            ..authorized.clone()
        };
        let with_api_key = Route {
            api_key_auth: Some(ApiKeyConfig::from_keys(["key"])),
            ..authorized.clone()
        };
        let plain = ServerConfig::default();
        let with_server_token = ServerConfig {
            jwt_auth: Some(JwtConfig::from_secret(SECRET)),
            ..ServerConfig::default()
        };

        assert!(plain.validate_route(&with_token).is_ok());
        assert!(with_server_token.validate_route(&authorized).is_ok());
        for route in [authorized, with_api_key] {
            let error = plain.validate_route(&route).expect_err("no token to read claims from");
            assert!(
                matches!(&error, ConfigError::UndefinedAuthScheme { route, scheme }
                    if route == "GET /orders" && scheme == "jwt_auth"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_runtime_refuses_only_the_values_that_it_would_ignore() {
        const UNSUPPORTED: &[&str] = &[
            "max_connections",
            "header_read_timeout_ms",
            "stop_accept_window_ms",
            "workers",
        ];
        let accepted = [
            ServerConfig::default(),
            ServerConfig {
                max_connections: Some(0),
                header_read_timeout_ms: None,
                stop_accept_window_ms: Some(0),
                port: 9000,
                ..ServerConfig::default()
            },
        ];
        let refused = [
            (
                "max_connections",
                ServerConfig {
                    max_connections: Some(10),
                    ..ServerConfig::default()
                },
            ),
            (
                "header_read_timeout_ms",
                ServerConfig {
                    header_read_timeout_ms: Some(0),
                    ..ServerConfig::default()
                },
            ),
            (
                "workers",
                ServerConfig {
                    workers: 4,
                    ..ServerConfig::default()
                },
            ),
        ];

        for config in accepted {
            assert!(config.validate_for_runtime("test", UNSUPPORTED).is_ok(), "{config:?}");
        }
        for (name, config) in refused {
            let error = config.validate_for_runtime("test", UNSUPPORTED).expect_err(name);
            assert!(
                matches!(&error, ConfigError::UnsupportedField { field, runtime } if field == name && runtime == "test"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_runtime_cannot_list_a_field_that_does_not_exist() {
        let error = ServerConfig::default()
            .validate_for_runtime("test", &["no_such_setting"])
            .expect_err("an unknown field");

        assert!(
            matches!(&error, ConfigError::InvalidValue { field, .. } if field == "no_such_setting"),
            "{error}"
        );
    }
}
