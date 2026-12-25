//! Security response headers.

use crate::error::ConfigError;
use axum::Router;
use axum::http::header::{
    CONTENT_SECURITY_POLICY, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderMap, HeaderName, HeaderValue};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tower::util::MapResponseLayer;

const NOSNIFF: HeaderValue = HeaderValue::from_static("nosniff");

const SECONDS_PER_YEAR: u64 = 31_536_000;

/// Optional security headers of every response.
///
/// The server always sends `X-Content-Type-Options: nosniff`, whatever this configuration says. A
/// header listed here is sent only when it is set, and never replaces one that a handler has set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityHeadersConfig {
    /// `Strict-Transport-Security`. Browsers ignore it on plain HTTP, so it needs a proxy that
    /// terminates TLS.
    pub hsts: Option<HstsConfig>,
    /// `X-Frame-Options`
    pub frame_options: Option<FrameOptions>,
    /// Sources of the `frame-ancestors` directive of `Content-Security-Policy`, for example
    /// `'self'` or `https://example.com`. Empty sends no directive.
    pub frame_ancestors: Vec<String>,
    /// `Referrer-Policy`
    pub referrer_policy: Option<ReferrerPolicy>,
}

/// HTTP Strict Transport Security settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HstsConfig {
    /// How long a browser uses HTTPS only, in seconds. `0` makes it forget the host.
    pub max_age_secs: u64,
    /// Apply the policy to every subdomain
    pub include_subdomains: bool,
    /// Consent to the preload lists of browsers. Requires `include_subdomains` and a
    /// `max_age_secs` of at least one year.
    pub preload: bool,
}

impl Default for HstsConfig {
    fn default() -> Self {
        Self {
            max_age_secs: SECONDS_PER_YEAR,
            include_subdomains: false,
            preload: false,
        }
    }
}

/// Values of `X-Frame-Options`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameOptions {
    /// No page may embed the response
    #[default]
    Deny,
    /// Only pages of the same origin may embed the response
    SameOrigin,
}

/// Values of `Referrer-Policy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferrerPolicy {
    /// Never send a referrer
    #[default]
    NoReferrer,
    /// Send the referrer to the same origin only
    SameOrigin,
    /// Send the origin only, and nothing from HTTPS to HTTP
    StrictOrigin,
    /// Send the full URL to the same origin and the origin elsewhere, and nothing from HTTPS to HTTP
    StrictOriginWhenCrossOrigin,
}

/// The header values that a [`SecurityHeadersConfig`] resolves to.
///
/// The default value sends `X-Content-Type-Options: nosniff` only.
#[derive(Debug, Clone, Default)]
pub(crate) struct SecurityHeaders {
    /// Headers that are added to a response that does not have them
    optional: Vec<(HeaderName, HeaderValue)>,
    /// The `Content-Security-Policy` that holds the `frame-ancestors` directive
    frame_ancestors: Option<HeaderValue>,
}

impl TryFrom<&SecurityHeadersConfig> for SecurityHeaders {
    type Error = ConfigError;

    fn try_from(config: &SecurityHeadersConfig) -> Result<Self, Self::Error> {
        let mut optional = Vec::new();
        if let Some(hsts) = &config.hsts {
            optional.push((STRICT_TRANSPORT_SECURITY, hsts_value(hsts)?));
        }
        if let Some(frame_options) = config.frame_options {
            let value = match frame_options {
                FrameOptions::Deny => "DENY",
                FrameOptions::SameOrigin => "SAMEORIGIN",
            };
            optional.push((X_FRAME_OPTIONS, HeaderValue::from_static(value)));
        }
        if let Some(referrer_policy) = config.referrer_policy {
            let value = match referrer_policy {
                ReferrerPolicy::NoReferrer => "no-referrer",
                ReferrerPolicy::SameOrigin => "same-origin",
                ReferrerPolicy::StrictOrigin => "strict-origin",
                ReferrerPolicy::StrictOriginWhenCrossOrigin => "strict-origin-when-cross-origin",
            };
            optional.push((REFERRER_POLICY, HeaderValue::from_static(value)));
        }

        Ok(Self {
            optional,
            frame_ancestors: frame_ancestors_value(&config.frame_ancestors)?,
        })
    }
}

impl SecurityHeaders {
    /// Add the headers to a response. Applying them twice has the effect of applying them once.
    pub(crate) fn apply(&self, headers: &mut HeaderMap) {
        headers.insert(X_CONTENT_TYPE_OPTIONS, NOSNIFF);
        for (name, value) in &self.optional {
            if !headers.contains_key(name) {
                headers.insert(name, value.clone());
            }
        }
        // A browser enforces every policy that a response has, so a second header limits framing
        // and leaves the policy of the application as it is.
        if let Some(value) = &self.frame_ancestors
            && !limits_frame_ancestors(headers)
        {
            headers.append(CONTENT_SECURITY_POLICY, value.clone());
        }
    }

    /// Add the headers to every response of the routes that `router` has now, its fallback included.
    pub(crate) fn wrap(self, router: Router) -> Router {
        let headers = Arc::new(self);
        router.layer(MapResponseLayer::new(move |mut response: Response| {
            headers.apply(response.headers_mut());
            response
        }))
    }
}

/// Add the headers of `config` to every response of the routes that `router` has now.
///
/// The `spikard` crate calls this after it merges routers into a router that has the headers.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidValue`] when a value of `config` cannot be sent.
#[doc(hidden)]
#[cfg_attr(alef, alef(skip))]
pub fn with_security_headers(router: Router, config: &SecurityHeadersConfig) -> Result<Router, ConfigError> {
    Ok(SecurityHeaders::try_from(config)?.wrap(router))
}

fn invalid(field: &str, reason: impl Into<String>) -> ConfigError {
    ConfigError::InvalidValue {
        field: format!("security_headers.{field}"),
        reason: reason.into(),
    }
}

fn hsts_value(hsts: &HstsConfig) -> Result<HeaderValue, ConfigError> {
    if hsts.preload && !(hsts.include_subdomains && hsts.max_age_secs >= SECONDS_PER_YEAR) {
        return Err(invalid(
            "hsts.preload",
            format!("preload requires include_subdomains and a max_age_secs of at least {SECONDS_PER_YEAR}"),
        ));
    }

    let mut value = format!("max-age={}", hsts.max_age_secs);
    if hsts.include_subdomains {
        value.push_str("; includeSubDomains");
    }
    if hsts.preload {
        value.push_str("; preload");
    }
    HeaderValue::try_from(value).map_err(|error| invalid("hsts", error.to_string()))
}

fn frame_ancestors_value(sources: &[String]) -> Result<Option<HeaderValue>, ConfigError> {
    const FIELD: &str = "frame_ancestors";

    if sources.is_empty() {
        return Ok(None);
    }
    for source in sources {
        if let Some(reason) = frame_ancestor_error(source) {
            return Err(invalid(FIELD, reason));
        }
    }
    if sources.len() > 1 && sources.iter().any(|source| source == "'none'") {
        return Err(invalid(FIELD, "'none' cannot be combined with another source"));
    }

    HeaderValue::try_from(format!("frame-ancestors {}", sources.join(" ")))
        .map(Some)
        .map_err(|error| invalid(FIELD, error.to_string()))
}

/// Why `source` cannot be a source of `frame-ancestors`, or `None` if it can.
///
/// The separators of a policy are refused, so that a source cannot add a directive.
fn frame_ancestor_error(source: &str) -> Option<String> {
    if source.is_empty() {
        return Some("a source is empty".to_string());
    }
    if !source
        .bytes()
        .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b';' | b','))
    {
        return Some(format!(
            "{source:?} contains a character that a source cannot have; list one source per entry"
        ));
    }
    if matches!(source, "self" | "none") {
        return Some(format!("write '{source}' with single quotes"));
    }
    if source.contains('\'') && !matches!(source, "'self'" | "'none'") {
        return Some(format!(
            "{source:?} is not allowed; 'self' and 'none' are the only quoted sources"
        ));
    }
    None
}

/// Whether a `Content-Security-Policy` of the response has a `frame-ancestors` directive.
fn limits_frame_ancestors(headers: &HeaderMap) -> bool {
    headers
        .get_all(CONTENT_SECURITY_POLICY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split([',', ';']))
        .filter_map(|directive| directive.split_ascii_whitespace().next())
        .any(|name| name.eq_ignore_ascii_case("frame-ancestors"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(config: &SecurityHeadersConfig, mut headers: HeaderMap) -> HeaderMap {
        SecurityHeaders::try_from(config)
            .expect("valid configuration")
            .apply(&mut headers);
        headers
    }

    fn rejected_field(config: &SecurityHeadersConfig) -> String {
        match SecurityHeaders::try_from(config) {
            Err(ConfigError::InvalidValue { field, .. }) => field,
            other => panic!("expected an invalid value, got {other:?}"),
        }
    }

    fn ancestors(sources: &[&str]) -> SecurityHeadersConfig {
        SecurityHeadersConfig {
            frame_ancestors: sources.iter().map(ToString::to_string).collect(),
            ..SecurityHeadersConfig::default()
        }
    }

    #[test]
    fn default_configuration_sends_nosniff_only() {
        let headers = applied(&SecurityHeadersConfig::default(), HeaderMap::new());

        assert_eq!(headers.len(), 1);
        assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[test]
    fn nosniff_replaces_the_value_of_the_application() {
        let mut headers = HeaderMap::new();
        headers.append(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("off"));
        headers.append(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("other"));

        let headers = applied(&SecurityHeadersConfig::default(), headers);

        let values: Vec<_> = headers.get_all(X_CONTENT_TYPE_OPTIONS).iter().collect();
        assert_eq!(values, ["nosniff"]);
    }

    #[test]
    fn hsts_directives_follow_the_configuration() {
        for (include_subdomains, preload, expected) in [
            (false, false, "max-age=31536000"),
            (true, false, "max-age=31536000; includeSubDomains"),
            (true, true, "max-age=31536000; includeSubDomains; preload"),
        ] {
            let config = SecurityHeadersConfig {
                hsts: Some(HstsConfig {
                    include_subdomains,
                    preload,
                    ..HstsConfig::default()
                }),
                ..SecurityHeadersConfig::default()
            };
            assert_eq!(applied(&config, HeaderMap::new())[STRICT_TRANSPORT_SECURITY], expected);
        }
    }

    #[test]
    fn preload_without_its_requirements_is_rejected() {
        for (include_subdomains, max_age_secs) in [(false, SECONDS_PER_YEAR), (true, SECONDS_PER_YEAR - 1)] {
            let config = SecurityHeadersConfig {
                hsts: Some(HstsConfig {
                    max_age_secs,
                    include_subdomains,
                    preload: true,
                }),
                ..SecurityHeadersConfig::default()
            };
            assert_eq!(rejected_field(&config), "security_headers.hsts.preload");
        }
    }

    #[test]
    fn every_referrer_policy_has_its_token() {
        for (policy, expected) in [
            (ReferrerPolicy::NoReferrer, "no-referrer"),
            (ReferrerPolicy::SameOrigin, "same-origin"),
            (ReferrerPolicy::StrictOrigin, "strict-origin"),
            (
                ReferrerPolicy::StrictOriginWhenCrossOrigin,
                "strict-origin-when-cross-origin",
            ),
        ] {
            let config = SecurityHeadersConfig {
                referrer_policy: Some(policy),
                ..SecurityHeadersConfig::default()
            };
            assert_eq!(applied(&config, HeaderMap::new())[REFERRER_POLICY], expected);
        }
    }

    #[test]
    fn frame_ancestors_leaves_another_policy_as_it_is() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'self'"));

        let headers = applied(&ancestors(&["'self'", "https://example.com"]), headers);

        let policies: Vec<_> = headers.get_all(CONTENT_SECURITY_POLICY).iter().collect();
        assert_eq!(
            policies,
            ["default-src 'self'", "frame-ancestors 'self' https://example.com"]
        );
    }

    #[test]
    fn frame_ancestors_of_the_application_wins() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'self'; Frame-Ancestors 'none'"),
        );

        let headers = applied(&ancestors(&["'self'"]), headers);

        assert_eq!(headers.get_all(CONTENT_SECURITY_POLICY).iter().count(), 1);
    }

    #[test]
    fn invalid_frame_ancestors_are_rejected() {
        for sources in [
            &[""][..],
            &["self"],
            &["none"],
            &["'unsafe-inline'"],
            &["'self' https://example.com"],
            &["https://example.com; script-src *"],
            &["https://example.com,*"],
            &["https://example.com\r\nx-injected: 1"],
            &["'none'", "https://example.com"],
        ] {
            assert_eq!(
                rejected_field(&ancestors(sources)),
                "security_headers.frame_ancestors",
                "{sources:?}"
            );
        }
    }

    #[test]
    fn applying_twice_changes_nothing() {
        let config = SecurityHeadersConfig {
            hsts: Some(HstsConfig::default()),
            frame_options: Some(FrameOptions::SameOrigin),
            referrer_policy: Some(ReferrerPolicy::SameOrigin),
            ..ancestors(&["'self'"])
        };

        let once = applied(&config, HeaderMap::new());
        let twice = applied(&config, once.clone());

        assert_eq!(once.len(), 5);
        assert_eq!(once[X_FRAME_OPTIONS], "SAMEORIGIN");
        assert_eq!(once, twice);
    }

    #[test]
    fn configuration_deserializes_with_defaults() {
        let config: SecurityHeadersConfig = serde_json::from_value(serde_json::json!({
            "hsts": {"include_subdomains": true},
            "frame_options": "same_origin",
            "referrer_policy": "strict_origin_when_cross_origin"
        }))
        .expect("configuration");

        assert_eq!(
            config,
            SecurityHeadersConfig {
                hsts: Some(HstsConfig {
                    include_subdomains: true,
                    ..HstsConfig::default()
                }),
                frame_options: Some(FrameOptions::SameOrigin),
                frame_ancestors: Vec::new(),
                referrer_policy: Some(ReferrerPolicy::StrictOriginWhenCrossOrigin),
            }
        );
    }
}
