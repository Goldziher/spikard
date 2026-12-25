//! Security schemes and the requirements that use them.

use serde::Serialize;

/// A way to authenticate, keyed by name in [`Api::security_schemes`](super::Api::security_schemes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SecurityScheme {
    #[serde(flatten)]
    pub kind: SecuritySchemeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The mechanism of a [`SecurityScheme`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecuritySchemeKind {
    HttpBearer {
        /// A hint about the token, such as `JWT`.
        #[serde(skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    HttpBasic,
    /// Another scheme of the `Authorization` header, in lower case.
    HttpOther {
        scheme: String,
    },
    ApiKey {
        location: ApiKeyLocation,
        /// Name of the header, query parameter or cookie.
        name: String,
    },
    #[serde(rename = "oauth2")]
    OAuth2 {
        flows: Vec<OAuthFlow>,
    },
    OpenIdConnect {
        url: String,
    },
    MutualTls,
    /// A mechanism of another format, such as `AsyncAPI`'s `scramSha256`.
    Other {
        name: String,
    },
}

/// Where an API key is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiKeyLocation {
    Header,
    Query,
    Cookie,
}

/// One flow of an `OAuth2` scheme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OAuthFlow {
    /// The flow's key in the spec, such as `authorizationCode`.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorization_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_url: Option<String>,
    /// Names of the available scopes.
    pub scopes: Vec<String>,
}

/// One way to satisfy an operation's security: all of `schemes` together.
///
/// An empty list is satisfied by an anonymous caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SecurityRequirement {
    pub schemes: Vec<SchemeUse>,
}

/// A scheme a [`SecurityRequirement`] names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SchemeUse {
    /// Key in [`Api::security_schemes`](super::Api::security_schemes).
    pub scheme: String,
    /// Scopes or roles the caller needs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
}
