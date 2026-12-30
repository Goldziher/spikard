//! Which request headers a span may show.

use crate::error::ConfigError;
use axum::http::header::{AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION, SET_COOKIE};
use axum::http::{HeaderMap, HeaderName};
use std::fmt;
use std::sync::Arc;

/// What takes the place of a value that is marked as sensitive.
pub(crate) const REDACTED: &str = "[redacted]";

/// The default of `ServerConfig::recorded_headers`, which spells the names out because alef reads only literals.
#[cfg(test)]
pub(crate) const DEFAULT_RECORDED_HEADERS: [&str; 5] =
    ["accept", "content-length", "content-type", "host", "user-agent"];

/// The headers of `ServerConfig::recorded_headers`. The value of any other header never reaches a span.
#[derive(Debug, Clone, Default)]
pub(crate) struct RecordedHeaders(Arc<[HeaderName]>);

impl RecordedHeaders {
    /// Read the names of the setting.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidValue`] for a name that no header can have, and for a header that holds
    /// credentials.
    pub(crate) fn from_config(names: &[String]) -> Result<Self, ConfigError> {
        let headers = names.iter().map(|name| {
            let header = HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| refused(format!("{name:?} is not the name of a header")))?;
            if [AUTHORIZATION, PROXY_AUTHORIZATION, COOKIE, SET_COOKIE].contains(&header) {
                return Err(refused(format!("`{header}` holds credentials, which no span may show")));
            }
            Ok(header)
        });
        headers.collect::<Result<_, _>>().map(Self)
    }

    /// Check that the header with an API key is not in the list. `setting` is the path of the API key setting.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidValue`] when the list has the header.
    pub(crate) fn refuse_api_key(&self, header: &str, setting: &str) -> Result<(), ConfigError> {
        if self
            .0
            .iter()
            .any(|recorded| recorded.as_str().eq_ignore_ascii_case(header))
        {
            return Err(refused(format!(
                "`{header}` holds the key of `{setting}`, which no span may show"
            )));
        }
        Ok(())
    }

    /// The listed headers that a request has. `None` when it has none of them.
    pub(crate) fn of<'a>(&'a self, headers: &'a HeaderMap) -> Option<ShownHeaders<'a>> {
        let is_present = self.0.iter().any(|name| headers.contains_key(name));
        is_present.then_some(ShownHeaders {
            shown: &self.0,
            headers,
        })
    }
}

fn refused(reason: String) -> ConfigError {
    ConfigError::InvalidValue {
        field: "recorded_headers".to_string(),
        reason,
    }
}

/// The part of a header map that a span may show. A value that is marked as sensitive is [`REDACTED`] here too.
pub(crate) struct ShownHeaders<'a> {
    shown: &'a [HeaderName],
    headers: &'a HeaderMap,
}

impl fmt::Debug for ShownHeaders<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let entries = self.shown.iter().flat_map(|name| {
            let values = self.headers.get_all(name).iter();
            values.map(move |value| {
                let text = if value.is_sensitive() {
                    REDACTED.into()
                } else {
                    String::from_utf8_lossy(value.as_bytes())
                };
                (name.as_str(), text)
            })
        });
        formatter.debug_map().entries(entries).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn recorded(names: &[&str]) -> Result<RecordedHeaders, ConfigError> {
        let names: Vec<String> = names.iter().map(ToString::to_string).collect();
        RecordedHeaders::from_config(&names)
    }

    fn shown(names: &[&str], headers: &HeaderMap) -> Option<String> {
        let recorded = recorded(names).expect("valid names");
        recorded.of(headers).map(|headers| format!("{headers:?}"))
    }

    fn request_headers() -> HeaderMap {
        let mut key = HeaderValue::from_static("secret-key");
        key.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert("user-agent", HeaderValue::from_static("curl/8"));
        headers.insert("authorization", HeaderValue::from_static("Bearer secret-token"));
        headers.append("x-tag", HeaderValue::from_static("a"));
        headers.append("x-tag", HeaderValue::from_static("b"));
        headers.insert("x-key", key);
        headers
    }

    #[test]
    fn the_configuration_records_the_default_headers() {
        assert_eq!(
            crate::ServerConfig::default().recorded_headers,
            DEFAULT_RECORDED_HEADERS
        );
    }

    #[test]
    fn only_listed_headers_are_shown() {
        let headers = request_headers();

        assert_eq!(
            shown(&DEFAULT_RECORDED_HEADERS, &headers).as_deref(),
            Some(r#"{"user-agent": "curl/8"}"#)
        );
        assert_eq!(
            shown(&["X-Tag"], &headers).as_deref(),
            Some(r#"{"x-tag": "a", "x-tag": "b"}"#)
        );
        assert_eq!(shown(&["x-other"], &headers), None);
        assert_eq!(shown(&[], &headers), None);
    }

    #[test]
    fn a_listed_header_that_is_marked_as_sensitive_is_redacted() {
        assert_eq!(
            shown(&["x-key"], &request_headers()).as_deref(),
            Some(r#"{"x-key": "[redacted]"}"#)
        );
    }

    #[test]
    fn a_header_with_credentials_cannot_be_listed() {
        for name in [
            "Authorization",
            "proxy-authorization",
            "Cookie",
            "set-cookie",
            "",
            "a b",
        ] {
            let error = recorded(&["host", name]).expect_err(name);

            assert!(
                matches!(&error, ConfigError::InvalidValue { field, .. } if field == "recorded_headers"),
                "{name}: {error}"
            );
        }
    }

    #[test]
    fn the_header_of_an_api_key_cannot_be_listed() {
        let listed = recorded(&["x-key"]).expect("a valid name");

        assert!(listed.refuse_api_key("X-Key", "server.api_key_auth").is_err());
        assert!(listed.refuse_api_key("x-api-key", "server.api_key_auth").is_ok());
    }
}
