//! The check of the `Origin` header for WebSocket handshakes.
//!
//! A browser does not apply CORS to a WebSocket handshake, so the server has to refuse the handshake
//! of a page that it does not trust.

use crate::error::{ConfigError, Error};
use axum::http::header::{HOST, ORIGIN};
use axum::http::uri::Authority;
use axum::http::{HeaderMap, HeaderName, Uri};
use spikard_core::{CorsConfig, ProblemCode};
use std::net::Ipv6Addr;

const ANY: &str = "*";

/// What a browser sends for a page without an origin, for example one in a sandboxed frame.
const NULL: &str = "null";

/// Which pages may open a connection.
///
/// A request without `Origin` does not come from a browser page and always passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OriginPolicy {
    /// Every origin, `null` included.
    Any,
    /// Only the listed origins. The origin of the server itself has to be listed too.
    Listed {
        /// The accepted origins
        origins: Vec<Origin>,
        /// Whether the list has `null`
        null: bool,
    },
    /// Only the origin that the request is sent to.
    SameOrigin,
}

impl OriginPolicy {
    /// The policy of a route: `allowed_origins` if it is set, else the origins of `cors`, else the same origin.
    ///
    /// A `*` in `cors` is not taken over: such a `cors` also means the same origin (ADR 0044). Only `allowed_origins`
    /// accepts every page.
    ///
    /// `field` is the path of the setting that holds `allowed_origins`; an error names it.
    ///
    /// A browser sends its cookies with every handshake, so a `cors` that combines any origin with credentials is an
    /// error here as it is for any other route.
    pub(crate) fn resolve(
        field: &str,
        allowed_origins: Option<&[String]>,
        cors: Option<&CorsConfig>,
    ) -> Result<Self, ConfigError> {
        match (allowed_origins, cors) {
            (Some(origins), _) => Self::listed(field, origins),
            (None, Some(cors)) => {
                let policy = Self::listed("cors.allowed_origins", &cors.allowed_origins)?;
                if policy != Self::Any {
                    return Ok(policy);
                }
                if cors.allow_credentials == Some(true) {
                    return Err(ConfigError::ForbiddenCorsPolicy {
                        field: "cors".to_string(),
                    });
                }
                Ok(Self::SameOrigin)
            }
            (None, None) => Ok(Self::SameOrigin),
        }
    }

    fn listed(field: &str, entries: &[String]) -> Result<Self, ConfigError> {
        let mut origins = Vec::new();
        let mut null = false;
        let mut any = false;
        for (index, entry) in entries.iter().enumerate() {
            match entry.as_str() {
                ANY => any = true,
                NULL => null = true,
                entry => origins.push(Origin::parse(entry).ok_or_else(|| ConfigError::InvalidValue {
                    field: format!("{field}[{index}]"),
                    reason: format!(
                        "{entry:?} is not an origin; use `scheme://host` or `scheme://host:port` without a path, \
                         `null` or `*`"
                    ),
                })?),
            }
        }
        Ok(if any { Self::Any } else { Self::Listed { origins, null } })
    }

    /// Refuse a request from a page that the policy does not accept, with 403 `origin_not_allowed`.
    ///
    /// `scheme` is the scheme that the client used. Pass `None` if it is not known, for example because a
    /// proxy may end TLS in front of the server; the scheme of the page is then not compared.
    pub(crate) fn check(&self, uri: &Uri, headers: &HeaderMap, scheme: Option<&str>) -> Result<(), Error> {
        if !headers.contains_key(ORIGIN) || self.accepts(uri, headers, scheme) {
            return Ok(());
        }
        tracing::debug!("refused a request because of its origin");
        Err(Error::Rejected {
            code: ProblemCode::OriginNotAllowed,
            detail: Some("The origin of the request is not allowed to connect".to_string()),
            retry_after: None,
        })
    }

    fn accepts(&self, uri: &Uri, headers: &HeaderMap, scheme: Option<&str>) -> bool {
        if *self == Self::Any {
            return true;
        }
        let Some(value) = single_value(headers, ORIGIN) else {
            return false;
        };
        if value == NULL {
            return matches!(self, Self::Listed { null: true, .. });
        }
        let Some(origin) = Origin::parse(value) else {
            return false;
        };
        match self {
            Self::Any => true,
            Self::Listed { origins, .. } => origins.contains(&origin),
            Self::SameOrigin => {
                // HTTP/2 sends the authority in the URI, HTTP/1.1 in `Host`. ~keep
                let authority = uri
                    .authority()
                    .map(Authority::as_str)
                    .or_else(|| single_value(headers, HOST));
                authority.and_then(|authority| Origin::new(scheme.unwrap_or(&origin.scheme), authority)) == Some(origin)
            }
        }
    }
}

/// The value of a header that is sent exactly once.
fn single_value(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

/// A scheme, a host and a port, in a form that `==` compares as RFC 6454 requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    scheme: String,
    host: String,
    port: Option<u16>,
}

impl Origin {
    fn parse(origin: &str) -> Option<Self> {
        let (scheme, authority) = origin.split_once("://")?;
        Self::new(scheme, authority)
    }

    fn new(scheme: &str, authority: &str) -> Option<Self> {
        let is_scheme = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'));
        if !is_scheme {
            return None;
        }
        let scheme = scheme.to_ascii_lowercase();
        let (host, port) = split_authority(authority)?;
        let port = port.or(match scheme.as_str() {
            "http" => Some(80),
            "https" => Some(443),
            _ => None,
        });
        Some(Self { scheme, host, port })
    }
}

/// Split `host` or `host:port`. The host is returned in lower case.
fn split_authority(authority: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (address, port) = rest.split_once(']')?;
        let address: Ipv6Addr = address.parse().ok()?;
        (format!("[{address}]"), port)
    } else {
        let (host, port) = authority.split_at(authority.find(':').unwrap_or(authority.len()));
        let is_host = !host.is_empty()
            && host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'));
        if !is_host {
            return None;
        }
        (host.to_ascii_lowercase(), port)
    };

    if port.is_empty() {
        return Some((host, None));
    }
    let digits = port.strip_prefix(':')?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((host, Some(digits.parse().ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, StatusCode};

    const FIELD: &str = "websocket.allowed_origins";

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn listed(origins: &[&str]) -> OriginPolicy {
        OriginPolicy::resolve(FIELD, Some(&strings(origins)), None).expect("valid origins")
    }

    fn headers(host: Option<&str>, origins: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert(HOST, HeaderValue::from_str(host).expect("host"));
        }
        for origin in origins {
            headers.append(ORIGIN, HeaderValue::from_str(origin).expect("origin"));
        }
        headers
    }

    fn accepts(policy: &OriginPolicy, host: &str, origin: &str) -> bool {
        policy
            .check(&Uri::from_static("/ws"), &headers(Some(host), &[origin]), None)
            .is_ok()
    }

    #[test]
    fn a_request_without_origin_passes_every_policy() {
        for policy in [
            OriginPolicy::Any,
            OriginPolicy::SameOrigin,
            listed(&["https://app.example.com"]),
            listed(&[]),
        ] {
            let result = policy.check(&Uri::from_static("/ws"), &headers(Some("example.com"), &[]), None);
            assert!(result.is_ok(), "{policy:?}");
        }
    }

    #[test]
    fn a_refused_origin_is_a_403_that_does_not_repeat_the_origin() {
        let error = OriginPolicy::SameOrigin
            .check(
                &Uri::from_static("/ws"),
                &headers(Some("example.com"), &["https://evil.example"]),
                None,
            )
            .expect_err("a foreign origin is refused");

        assert_eq!(error.status(), StatusCode::FORBIDDEN);
        assert_eq!(error.code(), ProblemCode::OriginNotAllowed);
        let problem = error.to_problem().to_json().expect("problem document");
        assert!(!problem.contains("evil.example"), "{problem}");
    }

    #[test]
    fn same_origin_compares_host_and_effective_port() {
        for (host, origin, expected) in [
            ("example.com", "https://example.com", true),
            ("example.com", "http://example.com", true),
            ("EXAMPLE.com", "https://example.com", true),
            ("example.com:443", "https://example.com", true),
            ("example.com:80", "https://example.com", false),
            ("localhost:8000", "http://localhost:8000", true),
            ("localhost:8000", "http://localhost:3000", false),
            ("localhost:8000", "http://localhost", false),
            ("[::1]:8000", "http://[0:0:0:0:0:0:0:1]:8000", true),
            ("[::1]:8000", "http://[::2]:8000", false),
            ("example.com", "https://sub.example.com", false),
            ("example.com", "https://example.com.evil.example", false),
            ("example.com", "https://evilexample.com", false),
            ("example.com", "null", false),
        ] {
            assert_eq!(
                accepts(&OriginPolicy::SameOrigin, host, origin),
                expected,
                "{host} {origin}"
            );
        }
    }

    #[test]
    fn same_origin_compares_the_scheme_when_it_is_known() {
        let check = |scheme| {
            OriginPolicy::SameOrigin
                .check(
                    &Uri::from_static("/ws"),
                    &headers(Some("example.com"), &["http://example.com"]),
                    Some(scheme),
                )
                .is_ok()
        };

        assert!(check("http"));
        assert!(!check("https"));
    }

    #[test]
    fn same_origin_uses_the_authority_of_an_http2_request() {
        let uri = Uri::from_static("https://example.com/ws");
        let check = |origin| {
            OriginPolicy::SameOrigin
                .check(&uri, &headers(None, &[origin]), None)
                .is_ok()
        };

        assert!(check("https://example.com"));
        assert!(!check("https://other.example"));
    }

    #[test]
    fn same_origin_refuses_a_request_without_one_usable_host() {
        let uri = Uri::from_static("/ws");
        let mut two_hosts = headers(Some("example.com"), &["https://example.com"]);
        two_hosts.append(HOST, HeaderValue::from_static("other.example"));

        assert!(OriginPolicy::SameOrigin.check(&uri, &two_hosts, None).is_err());
        assert!(
            OriginPolicy::SameOrigin
                .check(&uri, &headers(None, &["https://example.com"]), None)
                .is_err()
        );
        assert!(!accepts(
            &OriginPolicy::SameOrigin,
            "user@example.com",
            "https://example.com"
        ));
    }

    #[test]
    fn a_repeated_or_malformed_origin_is_refused() {
        let policy = listed(&["https://example.com"]);
        let repeated = headers(Some("example.com"), &["https://example.com", "https://evil.example"]);
        assert!(policy.check(&Uri::from_static("/ws"), &repeated, None).is_err());

        for origin in [
            "",
            "example.com",
            "https://",
            "https://example.com/",
            "https://example.com:",
            "https://example.com:+443",
            "https://example.com:65536",
            "https://user@example.com",
            "https://example.com, https://evil.example",
        ] {
            assert!(!accepts(&policy, "example.com", origin), "{origin:?}");
        }

        let mut not_ascii = headers(Some("example.com"), &[]);
        not_ascii.insert(
            ORIGIN,
            HeaderValue::from_bytes(b"https://\xff.example").expect("opaque value"),
        );
        assert!(policy.check(&Uri::from_static("/ws"), &not_ascii, None).is_err());
    }

    #[test]
    fn a_list_replaces_the_same_origin_rule() {
        let policy = listed(&[
            "https://App.example.com",
            "http://localhost:3000",
            "chrome-extension://abcdef",
        ]);

        for (origin, expected) in [
            ("https://app.example.com", true),
            ("https://app.example.com:443", true),
            ("http://app.example.com", false),
            ("http://localhost:3000", true),
            ("http://localhost:3001", false),
            ("chrome-extension://abcdef", true),
            ("chrome-extension://fedcba", false),
            ("https://api.example.com", false),
            ("null", false),
        ] {
            assert_eq!(accepts(&policy, "api.example.com", origin), expected, "{origin}");
        }
        assert!(!accepts(&listed(&[]), "example.com", "https://example.com"));
    }

    #[test]
    fn null_has_to_be_listed_and_a_wildcard_accepts_everything() {
        assert!(accepts(&listed(&["null"]), "example.com", "null"));
        assert!(!accepts(&listed(&["null"]), "example.com", "https://other.example"));
        assert_eq!(listed(&["https://example.com", "*"]), OriginPolicy::Any);
        assert!(accepts(&OriginPolicy::Any, "example.com", "null"));
        assert!(accepts(&OriginPolicy::Any, "example.com", "https://other.example"));
    }

    #[test]
    fn the_cors_policy_applies_only_without_an_own_list() {
        let cors = CorsConfig {
            allowed_origins: strings(&["https://cors.example"]),
            ..CorsConfig::default()
        };
        let own = strings(&["https://own.example"]);
        let resolve = |own, cors| OriginPolicy::resolve(FIELD, own, cors).expect("valid origins");

        let from_cors = resolve(None, Some(&cors));
        assert!(accepts(&from_cors, "example.com", "https://cors.example"));
        assert!(!accepts(&from_cors, "example.com", "https://own.example"));

        let from_own = resolve(Some(own.as_slice()), Some(&cors));
        assert!(accepts(&from_own, "example.com", "https://own.example"));
        assert!(!accepts(&from_own, "example.com", "https://cors.example"));

        assert_eq!(resolve(None, None), OriginPolicy::SameOrigin);
        assert_eq!(resolve(None, Some(&CorsConfig::default())), OriginPolicy::SameOrigin);
    }

    #[test]
    fn a_wildcard_of_the_cors_policy_is_not_taken_over() {
        let cors = CorsConfig {
            allowed_origins: strings(&["https://cors.example", "*"]),
            ..CorsConfig::default()
        };
        let any = strings(&["*"]);

        assert_eq!(
            OriginPolicy::resolve(FIELD, None, Some(&cors)).expect("valid origins"),
            OriginPolicy::SameOrigin
        );
        assert_eq!(
            OriginPolicy::resolve(FIELD, Some(&any), Some(&cors)).expect("valid origins"),
            OriginPolicy::Any
        );
    }

    #[test]
    fn a_cors_policy_with_credentials_needs_a_list() {
        let resolve = |origins: &[&str]| {
            let cors = CorsConfig {
                allowed_origins: strings(origins),
                allow_credentials: Some(true),
                ..CorsConfig::default()
            };
            OriginPolicy::resolve(FIELD, None, Some(&cors))
        };

        assert!(resolve(&["https://app.example.com"]).is_ok());
        let error = resolve(&["https://app.example.com", "*"]).expect_err("any origin with credentials");
        assert!(
            matches!(&error, ConfigError::ForbiddenCorsPolicy { field } if field == "cors"),
            "{error}"
        );
    }

    #[test]
    fn an_entry_that_is_not_an_origin_is_a_configuration_error() {
        for entry in [
            "example.com",
            "https://example.com/",
            "https://*.example.com",
            "https://user@example.com",
            "",
        ] {
            let origins = strings(&["*", entry]);
            let error = OriginPolicy::resolve(FIELD, Some(&origins), None).expect_err(entry);

            assert!(
                matches!(&error, ConfigError::InvalidValue { field, .. } if field == "websocket.allowed_origins[1]"),
                "{error}"
            );
        }
    }
}
