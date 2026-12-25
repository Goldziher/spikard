//! The settings that no server can use.

use super::ServerConfig;
use crate::ConfigError;
use crate::auth::ApiKeyVerifier;
use crate::auth::jwt::JwtVerifier;
#[cfg(not(target_arch = "wasm32"))]
use crate::rate_limiter::RateLimiter;
#[cfg(not(target_arch = "wasm32"))]
use crate::server::{client_address::TrustedProxies, security_headers::SecurityHeaders};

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
            if let Some(config) = &self.rate_limit {
                RateLimiter::from_config("rate_limit", config)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ApiKeyConfig, RateLimitConfig, SecurityHeadersConfig};

    #[test]
    fn the_presets_are_valid() {
        for config in [ServerConfig::default(), ServerConfig::development()] {
            assert!(config.validate().is_ok(), "{config:?}");
        }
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
}
