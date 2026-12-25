use http::HeaderName;
use jiff::Timestamp;
use jiff::fmt::rfc2822::DateTimePrinter;
use std::fmt;
use std::time::{Duration, SystemTime};

/// A cookie to store in the client
///
/// A new cookie has no attributes: it lasts for the session of the browser, scripts can read it and it is also sent
/// over plain HTTP. Set [`secure`](Self::secure) and [`http_only`](Self::http_only) for a session cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SetCookie {
    name: String,
    value: String,
    path: Option<String>,
    domain: Option<String>,
    max_age: Option<Duration>,
    expires: Option<String>,
    secure: bool,
    http_only: bool,
    same_site: Option<SameSite>,
}

/// When a browser sends a cookie with a request that another site started
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SameSite {
    /// Never
    Strict,
    /// Only when the user follows a link to the site
    Lax,
    /// Always. Browsers require a secure cookie, so this also sends `Secure`.
    None,
}

/// A part of a cookie that a `set-cookie` header cannot carry
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidCookie {
    /// The name is empty or is not a token
    #[error("the cookie name {name:?} is not a token")]
    Name {
        /// The rejected name
        name: String,
    },
    /// The value contains a character outside the cookie grammar
    #[error("the value of the cookie {name:?} has a character that must be encoded, for example percent-encoded")]
    Value {
        /// The name of the cookie
        name: String,
    },
    /// The path or the domain contains a control character, a semicolon or a character that is not ASCII
    #[error("the cookie {attribute} {value:?} has a character that is not allowed")]
    Attribute {
        /// The name of the attribute
        attribute: &'static str,
        /// The rejected value
        value: String,
    },
    /// The expiration time is outside the range of an HTTP date
    #[error("the expiration time of the cookie has no HTTP date")]
    Expires,
}

impl SetCookie {
    /// Create a cookie.
    ///
    /// # Errors
    ///
    /// Returns an error when the name is not a token of RFC 9110, or when the value has a character that RFC 6265
    /// excludes: white space, `"`, `,`, `;`, `\`, a control character or one that is not ASCII. Encode such a value,
    /// for example with percent-encoding.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Result<Self, InvalidCookie> {
        let (name, value) = (name.into(), value.into());
        // A header name has the same grammar as a cookie name.
        if HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(InvalidCookie::Name { name });
        }
        if !value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b',' | b';' | b'\\'))
        {
            return Err(InvalidCookie::Value { name });
        }
        Ok(Self {
            name,
            value,
            path: None,
            domain: None,
            max_age: None,
            expires: None,
            secure: false,
            http_only: false,
            same_site: None,
        })
    }

    /// Send the cookie only to paths below this one.
    ///
    /// # Errors
    ///
    /// Returns an error when the path has a control character, a semicolon or a character that is not ASCII.
    pub fn path(mut self, path: impl Into<String>) -> Result<Self, InvalidCookie> {
        self.path = Some(attribute("path", path.into())?);
        Ok(self)
    }

    /// Send the cookie also to the subdomains of this domain.
    ///
    /// # Errors
    ///
    /// Returns an error when the domain has a control character, a semicolon or a character that is not ASCII.
    pub fn domain(mut self, domain: impl Into<String>) -> Result<Self, InvalidCookie> {
        self.domain = Some(attribute("domain", domain.into())?);
        Ok(self)
    }

    /// Delete the cookie after this time, in whole seconds. Zero deletes it at once.
    #[must_use]
    pub const fn max_age(mut self, max_age: Duration) -> Self {
        self.max_age = Some(max_age);
        self
    }

    /// Delete the cookie at this time. A client that supports `max_age` prefers it.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidCookie::Expires`] when the time has no HTTP date, for example before the year 0.
    pub fn expires(mut self, expires: SystemTime) -> Result<Self, InvalidCookie> {
        let date = Timestamp::try_from(expires)
            .and_then(|time| DateTimePrinter::new().timestamp_to_rfc9110_string(&time))
            .map_err(|_| InvalidCookie::Expires)?;
        self.expires = Some(date);
        Ok(self)
    }

    /// Send the cookie only over HTTPS.
    #[must_use]
    pub const fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    /// Hide the cookie from scripts.
    #[must_use]
    pub const fn http_only(mut self) -> Self {
        self.http_only = true;
        self
    }

    /// Limit the requests from other sites that carry the cookie.
    #[must_use]
    pub const fn same_site(mut self, same_site: SameSite) -> Self {
        self.same_site = Some(same_site);
        self
    }
}

fn attribute(attribute: &'static str, value: String) -> Result<String, InvalidCookie> {
    if value
        .bytes()
        .all(|byte| (byte.is_ascii_graphic() || byte == b' ') && byte != b';')
    {
        Ok(value)
    } else {
        Err(InvalidCookie::Attribute { attribute, value })
    }
}

/// The value of the `set-cookie` header
impl fmt::Display for SetCookie {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}", self.name, self.value)?;
        if let Some(path) = &self.path {
            write!(f, "; Path={path}")?;
        }
        if let Some(domain) = &self.domain {
            write!(f, "; Domain={domain}")?;
        }
        if let Some(max_age) = self.max_age {
            write!(f, "; Max-Age={}", max_age.as_secs())?;
        }
        if let Some(expires) = &self.expires {
            write!(f, "; Expires={expires}")?;
        }
        if self.secure || self.same_site == Some(SameSite::None) {
            f.write_str("; Secure")?;
        }
        if self.http_only {
            f.write_str("; HttpOnly")?;
        }
        match self.same_site {
            Some(SameSite::Strict) => f.write_str("; SameSite=Strict"),
            Some(SameSite::Lax) => f.write_str("; SameSite=Lax"),
            Some(SameSite::None) => f.write_str("; SameSite=None"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_cookie_has_no_attributes() {
        assert_eq!(
            SetCookie::new("session_id", "abc123").unwrap().to_string(),
            "session_id=abc123"
        );
        assert_eq!(SetCookie::new("empty", "").unwrap().to_string(), "empty=");
    }

    #[test]
    fn every_attribute_is_written() {
        let cookie = SetCookie::new("session", "token")
            .unwrap()
            .path("/app")
            .unwrap()
            .domain("example.com")
            .unwrap()
            .max_age(Duration::from_millis(3_600_500))
            .expires(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
            .unwrap()
            .secure()
            .http_only()
            .same_site(SameSite::Lax);

        assert_eq!(
            cookie.to_string(),
            "session=token; Path=/app; Domain=example.com; Max-Age=3600; \
             Expires=Thu, 01 Jan 1970 00:00:01 GMT; Secure; HttpOnly; SameSite=Lax"
        );
    }

    #[test]
    fn a_cookie_for_every_site_is_secure() {
        let cookie = SetCookie::new("a", "1").unwrap();
        assert_eq!(
            cookie.clone().same_site(SameSite::None).to_string(),
            "a=1; Secure; SameSite=None"
        );
        assert_eq!(cookie.same_site(SameSite::Strict).to_string(), "a=1; SameSite=Strict");
    }

    #[test]
    fn a_name_must_be_a_token() {
        for name in ["", "a b", "a=b", "a;b", "a\r\nb", "é"] {
            assert_eq!(
                SetCookie::new(name, "1"),
                Err(InvalidCookie::Name { name: name.to_string() })
            );
        }
    }

    #[test]
    fn a_value_cannot_add_an_attribute_or_a_header() {
        for value in [
            "a; Domain=evil.example",
            "a\r\nx: y",
            "a b",
            "a,b",
            "\"a\"",
            "a\\b",
            "é",
        ] {
            assert_eq!(
                SetCookie::new("n", value),
                Err(InvalidCookie::Value { name: "n".to_string() }),
                "{value:?}"
            );
        }
    }

    #[test]
    fn an_attribute_cannot_add_another_one() {
        for value in ["/; Secure", "/\n", "/é"] {
            let cookie = SetCookie::new("n", "v").unwrap();
            let error = |attribute| {
                Err(InvalidCookie::Attribute {
                    attribute,
                    value: value.to_string(),
                })
            };
            assert_eq!(cookie.clone().path(value), error("path"));
            assert_eq!(cookie.domain(value), error("domain"));
        }
    }
}
