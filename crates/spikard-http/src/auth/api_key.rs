//! API key authentication.
//!
//! The configured keys are hashed once, when the router is built. A request is checked by comparing
//! digests in constant time, so the response time does not depend on how much of a key is right.

use super::{API_KEY_CHALLENGE, unauthorized};
use crate::{ApiKeyConfig, ConfigError, Error, Route, SecretString, ServerConfig};
use axum::http::{
    HeaderMap, HeaderName, Uri,
    header::{AUTHORIZATION, COOKIE},
};
#[cfg(feature = "unstable-axum")]
use axum::{
    body::Body,
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
#[cfg(feature = "unstable-axum")]
use std::sync::Arc;
use subtle::{Choice, ConstantTimeEq};

type KeyDigest = [u8; 32];

/// The API keys of a server or a route, ready to check requests.
///
/// It holds the SHA-256 digests of the keys, not the keys.
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct ApiKeyVerifier {
    digests: Box<[KeyDigest]>,
    header_name: HeaderName,
    query_parameter: Option<String>,
}

impl std::fmt::Debug for ApiKeyVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiKeyVerifier")
            .field("keys", &self.digests.len())
            .field("header_name", &self.header_name)
            .field("query_parameter", &self.query_parameter)
            .finish()
    }
}

impl ApiKeyVerifier {
    /// Hash the keys of a configuration. `field` is its path, for example `server.api_key_auth`, and
    /// starts the message of an error.
    ///
    /// # Errors
    /// Returns [`ConfigError::InvalidValue`] when there is no key, a key is empty, the header name is not
    /// valid, or the name of the query parameter is empty.
    pub fn new(field: &str, config: &ApiKeyConfig) -> Result<Self, ConfigError> {
        let invalid = |setting: &str, reason: &str| ConfigError::InvalidValue {
            field: format!("{field}.{setting}"),
            reason: reason.to_string(),
        };

        if config.keys.is_empty() {
            return Err(invalid("keys", "the list is empty; add at least one key"));
        }
        if config.keys.iter().any(SecretString::is_empty) {
            return Err(invalid("keys", "a key is empty; remove it"));
        }
        let header_name = HeaderName::from_bytes(config.effective_header_name().as_bytes())
            .map_err(|_| invalid("header_name", "the value is not a valid header name"))?;
        if config.query_parameter.as_ref().is_some_and(String::is_empty) {
            return Err(invalid(
                "query_parameter",
                "the name is empty; name a parameter or remove the setting",
            ));
        }

        Ok(Self {
            digests: config
                .keys
                .iter()
                .map(|key| digest(key.expose_secret().as_bytes()))
                .collect(),
            header_name,
            query_parameter: config.query_parameter.clone(),
        })
    }

    /// Accept a request that carries one of the keys.
    ///
    /// The reason of a rejection is logged with the ID of the request.
    pub(crate) fn authenticate(&self, headers: &HeaderMap, uri: &Uri) -> Result<(), Error> {
        self.verify(headers, uri).map_err(|reason| {
            tracing::info!(
                request_id = headers.get("x-request-id").and_then(|id| id.to_str().ok()),
                reason,
                "API key authentication failed"
            );
            unauthorized(API_KEY_CHALLENGE, reason)
        })
    }

    /// Check the key of a request. The error is the reason for the log.
    fn verify(&self, headers: &HeaderMap, uri: &Uri) -> Result<(), &'static str> {
        let accepted = if let Some(value) = headers.get(&self.header_name) {
            self.accepts(value.as_bytes())
        } else if let Some(key) = self.key_from_query(uri) {
            self.accepts(key.as_bytes())
        } else {
            return Err("the request has no API key");
        };

        if accepted {
            Ok(())
        } else {
            Err("the API key is not a configured key")
        }
    }

    /// Compare with every digest, without stopping at a match, so that the time does not tell which key
    /// matched.
    fn accepts(&self, key: &[u8]) -> bool {
        let presented = digest(key);
        let found = self
            .digests
            .iter()
            .fold(Choice::from(0), |found, known| found | known[..].ct_eq(&presented[..]));
        found.into()
    }

    fn key_from_query<'a>(&self, uri: &'a Uri) -> Option<Cow<'a, str>> {
        let parameter = self.query_parameter.as_deref()?;
        url::form_urlencoded::parse(uri.query()?.as_bytes())
            .find(|(name, _)| name == parameter)
            .map(|(_, value)| value)
    }
}

fn digest(key: &[u8]) -> KeyDigest {
    Sha256::digest(key).into()
}

/// Accept a request that carries one of the configured API keys.
///
/// Reads the key from the configured header and, only when [`ApiKeyConfig::query_parameter`] is set, from that
/// query parameter. Every rejection gets the same 401 problem, so the response does not tell whether the key was
/// missing or wrong. The reason is logged with the ID of the request.
///
/// Needs the feature `unstable-axum`.
#[cfg(feature = "unstable-axum")]
pub async fn api_key_auth_middleware(
    State(verifier): State<Arc<ApiKeyVerifier>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    match verifier.authenticate(request.headers(), request.uri()) {
        Ok(()) => next.run(request).await,
        Err(error) => error.into_axum(),
    }
}

/// The request headers that can carry a credential, for the layer that marks them as sensitive.
///
/// Empty when neither the server nor a route authenticates requests. A name that is not a valid header name
/// is left out, because [`ApiKeyVerifier::new`] rejects it.
#[must_use]
pub fn credential_headers<'a>(config: &ServerConfig, routes: impl Iterator<Item = &'a Route>) -> Vec<HeaderName> {
    let mut uses_jwt = config.jwt_auth.is_some();
    let mut api_key_headers: Vec<&str> = config
        .api_key_auth
        .iter()
        .map(ApiKeyConfig::effective_header_name)
        .collect();
    for route in routes {
        uses_jwt |= route.jwt_auth.is_some();
        api_key_headers.extend(route.api_key_auth.iter().map(ApiKeyConfig::effective_header_name));
    }
    if !uses_jwt && api_key_headers.is_empty() {
        return Vec::new();
    }

    let mut headers = vec![AUTHORIZATION, COOKIE];
    for name in api_key_headers {
        if let Ok(name) = HeaderName::from_bytes(name.as_bytes())
            && !headers.contains(&name)
        {
            headers.push(name);
        }
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JwtConfig;
    use axum::http::HeaderValue;

    fn config(query_parameter: Option<&str>) -> ApiKeyConfig {
        ApiKeyConfig {
            query_parameter: query_parameter.map(str::to_string),
            ..ApiKeyConfig::from_keys(["first-key", "second key+1"])
        }
    }

    fn verifier(query_parameter: Option<&str>) -> ApiKeyVerifier {
        ApiKeyVerifier::new("server.api_key_auth", &config(query_parameter)).expect("the configuration is valid")
    }

    fn is_accepted(verifier: &ApiKeyVerifier, header: Option<&str>, uri: &str) -> bool {
        let mut headers = HeaderMap::new();
        if let Some(value) = header {
            headers.insert("x-api-key", HeaderValue::from_str(value).expect("header value"));
        }
        verifier.verify(&headers, &uri.parse().expect("uri")).is_ok()
    }

    #[test]
    fn a_digest_is_sha_256() {
        // The "abc" test vector of FIPS 180-4.
        let expected = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23, 0xb0, 0x03,
            0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
        ];
        assert_eq!(digest(b"abc"), expected);
    }

    #[test]
    fn every_configured_key_is_accepted_from_the_header() {
        let verifier = verifier(None);
        assert!(is_accepted(&verifier, Some("first-key"), "/"));
        assert!(is_accepted(&verifier, Some("second key+1"), "/"));
    }

    #[test]
    fn a_key_that_is_not_configured_is_rejected() {
        let verifier = verifier(None);
        for key in ["first-ke", "first-key1", "FIRST-KEY", ""] {
            assert!(!is_accepted(&verifier, Some(key), "/"), "accepted {key:?}");
        }
    }

    #[test]
    fn the_query_is_ignored_by_default() {
        let verifier = verifier(None);
        for name in ["api_key", "apiKey", "key"] {
            assert!(
                !is_accepted(&verifier, None, &format!("/?{name}=first-key")),
                "accepted ?{name}="
            );
        }
    }

    #[test]
    fn only_the_configured_query_parameter_is_read() {
        let verifier = verifier(Some("token"));
        assert!(is_accepted(&verifier, None, "/?a=b&token=first-key&c=d"));
        assert!(!is_accepted(&verifier, None, "/?api_key=first-key"));
        assert!(!is_accepted(&verifier, None, "/?token"));
        assert!(!is_accepted(&verifier, None, "/"));
    }

    #[test]
    fn a_key_in_the_query_is_percent_decoded() {
        assert!(is_accepted(
            &verifier(Some("api_key")),
            None,
            "/?api_key=second%20key%2B1"
        ));
    }

    #[test]
    fn a_wrong_key_in_the_header_is_not_rescued_by_the_query() {
        assert!(!is_accepted(
            &verifier(Some("api_key")),
            Some("wrong"),
            "/?api_key=first-key"
        ));
    }

    #[test]
    fn a_configuration_that_cannot_work_is_rejected() {
        let cases = [
            (
                ApiKeyConfig::default(),
                "server.api_key_auth.keys: the list is empty; add at least one key",
            ),
            (
                ApiKeyConfig::from_keys(["marker-key", ""]),
                "server.api_key_auth.keys: a key is empty; remove it",
            ),
            (
                config(None).with_header_name("not a header"),
                "server.api_key_auth.header_name: the value is not a valid header name",
            ),
            (
                config(Some("")),
                "server.api_key_auth.query_parameter: the name is empty; name a parameter or remove the setting",
            ),
        ];
        for (config, message) in cases {
            let error = ApiKeyVerifier::new("server.api_key_auth", &config).expect_err(message);
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn debug_output_has_no_key() {
        let debug = format!("{:?}", verifier(None));
        assert!(debug.contains("keys: 2"), "{debug}");
        assert!(!debug.contains("first-key"), "{debug}");
    }

    #[test]
    fn credential_headers_cover_the_server_and_every_route() {
        let route = |header_name: &str| Route {
            api_key_auth: Some(ApiKeyConfig::from_keys(["k"]).with_header_name(header_name)),
            ..Route::default()
        };
        let routes = [route("X-Route-Key"), route("x-api-key"), Route::default()];
        let config = ServerConfig {
            api_key_auth: Some(config(None)),
            ..ServerConfig::default()
        };

        assert_eq!(
            credential_headers(&config, routes.iter()),
            [
                AUTHORIZATION,
                COOKIE,
                HeaderName::from_static("x-api-key"),
                HeaderName::from_static("x-route-key"),
            ]
        );
    }

    #[test]
    fn credential_headers_are_empty_without_authentication() {
        let config = ServerConfig::default();
        assert!(credential_headers(&config, [Route::default()].iter()).is_empty());

        let jwt_route = Route {
            jwt_auth: Some(JwtConfig::from_secret("a-test-secret-that-has-32-bytes!")),
            ..Route::default()
        };
        assert_eq!(credential_headers(&config, [jwt_route].iter()), [AUTHORIZATION, COOKIE]);
    }
}
