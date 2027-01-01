//! The streamable HTTP transport, which every request has to authenticate for.

use super::address::{ListenAddress, is_loopback};
use super::server::{McpServerError, SpikardMcp};
use crate::MCP_TOKEN_VARIABLE;
use crate::workspace::Workspace;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};
use std::fmt::{self, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use thiserror::Error;

/// Path of the MCP endpoint.
const ENDPOINT: &str = "/mcp";

/// Shortest token that is accepted. A generated token has twice the length.
const MIN_TOKEN_LENGTH: usize = 32;

const UNAUTHORIZED_BODY: &str = r#"{"type":"https://goldziher.github.io/spikard/errors/unauthorized","title":"Unauthorized","status":401,"detail":"Send the token of the MCP server as `Authorization: Bearer <token>`.","code":"unauthorized"}"#;

/// Why there is no usable token. The messages never contain the token.
#[derive(Debug, Error)]
pub enum TokenError {
    /// The configured token is not usable
    #[error(
        "{MCP_TOKEN_VARIABLE} needs at least {MIN_TOKEN_LENGTH} characters, which may be letters, digits and -._~+/="
    )]
    Unusable,

    /// The operating system has no random numbers
    #[error("cannot generate a token")]
    Random(#[source] getrandom::Error),
}

/// Secret that a client has to send with every request. Its debug output does not contain it.
#[derive(Clone)]
pub struct BearerToken(Arc<str>);

impl fmt::Debug for BearerToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BearerToken(..)")
    }
}

impl BearerToken {
    /// Use a token that the user chose.
    ///
    /// # Errors
    ///
    /// Returns an error if the token is too short or cannot be sent in a header.
    pub fn new(token: &str) -> Result<Self, TokenError> {
        let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~+/=".contains(&byte);
        if token.len() < MIN_TOKEN_LENGTH || !token.bytes().all(is_allowed) {
            return Err(TokenError::Unusable);
        }
        Ok(Self(token.into()))
    }

    /// Read the token from the environment, or return `None` if the variable is not set.
    ///
    /// # Errors
    ///
    /// Returns an error if the variable is set to a token that is not usable, such as an empty one.
    pub fn from_environment() -> Result<Option<Self>, TokenError> {
        std::env::var_os(MCP_TOKEN_VARIABLE)
            .map(|token| Self::new(token.to_str().ok_or(TokenError::Unusable)?))
            .transpose()
    }

    /// Generate a token with 256 random bits.
    ///
    /// # Errors
    ///
    /// Returns an error if the operating system has no random numbers.
    pub fn generate() -> Result<Self, TokenError> {
        let mut random = [0_u8; 32];
        getrandom::fill(&mut random).map_err(TokenError::Random)?;
        let mut token = String::with_capacity(2 * random.len());
        for byte in random {
            let _ = write!(token, "{byte:02x}");
        }
        Ok(Self(token.into()))
    }

    /// The token itself, to show it to the user once.
    #[must_use]
    pub fn reveal(&self) -> &str {
        &self.0
    }

    /// Whether the request carries the token. The time of the comparison depends on the length only.
    fn authorizes(&self, headers: &HeaderMap) -> bool {
        let mut values = headers.get_all(header::AUTHORIZATION).iter();
        let (Some(value), None) = (values.next(), values.next()) else {
            return false;
        };
        let Some((scheme, token)) = value.to_str().ok().and_then(|value| value.split_once(' ')) else {
            return false;
        };
        scheme.eq_ignore_ascii_case("bearer") && bool::from(token.trim().as_bytes().ct_eq(self.0.as_bytes()))
    }
}

async fn require_token(State(token): State<BearerToken>, mut request: Request, next: Next) -> Response {
    if !token.authorizes(request.headers()) {
        return (
            StatusCode::UNAUTHORIZED,
            [
                (header::WWW_AUTHENTICATE, "Bearer"),
                (header::CONTENT_TYPE, "application/problem+json"),
            ],
            UNAUTHORIZED_BODY,
        )
            .into_response();
    }
    // The MCP library passes the headers on with the message and logs messages. Neither needs the token.
    request.headers_mut().remove(header::AUTHORIZATION);
    next.run(request).await
}

/// Origins of pages that the server itself would serve. Every other origin is a foreign website.
fn own_origins(address: SocketAddr) -> Vec<String> {
    let port = address.port();
    if is_loopback(address.ip()) {
        let mut origins = ["localhost", "127.0.0.1", "[::1]"]
            .map(|host| format!("http://{host}:{port}"))
            .to_vec();
        // Every address in 127.0.0.0/8 is loopback, so the server may listen on another one.
        let bound = format!("http://{address}");
        if !origins.contains(&bound) {
            origins.push(bound);
        }
        origins
    } else if address.ip().is_unspecified() {
        Vec::new()
    } else {
        vec![format!("http://{address}")]
    }
}

/// Names under which this machine reaches a server on the loopback address `bound`.
fn own_hosts(bound: IpAddr) -> [String; 4] {
    [
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
        bound.to_string(),
    ]
}

fn transport_config(address: SocketAddr) -> StreamableHttpServerConfig {
    // The sessions of rmcp belong to the revisions with an `initialize` handshake. Every request has to name its
    // revision in a header and in its `_meta`, else rmcp would take it for one of an earlier revision.
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_stateless_protocol_metadata_required(true)
        .with_allowed_origins(own_origins(address))
        .enforce_origin_validation();
    if is_loopback(address.ip()) {
        config.with_allowed_hosts(own_hosts(address.ip()))
    } else {
        // The names under which other machines know this one are unknown. A website that rebinds its name to
        // this address still has no token and sends its own origin.
        config.disable_allowed_hosts()
    }
}

/// Start the MCP server over the streamable HTTP transport. Requests without `token` are answered with 401.
///
/// # Errors
///
/// Returns an error if the address is not available or the transport fails while serving.
pub async fn start_mcp_server_http(
    workspace: Workspace,
    address: ListenAddress,
    token: BearerToken,
) -> Result<(), McpServerError> {
    let listener = tokio::net::TcpListener::bind(address.socket())
        .await
        .map_err(McpServerError::transport)?;
    let address = listener.local_addr().map_err(McpServerError::transport)?;

    let service = StreamableHttpService::new(
        move || Ok(SpikardMcp::new(workspace.clone())),
        NeverSessionManager::default().into(),
        transport_config(address),
    );
    let router = Router::new()
        .nest_service(ENDPOINT, service)
        .layer(middleware::from_fn_with_state(token, require_token));

    let url = format!("http://{address}{ENDPOINT}");
    tracing::info!(%url, "listening for MCP clients");
    axum::serve(listener, router).await.map_err(McpServerError::transport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn headers(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(
                header::AUTHORIZATION,
                HeaderValue::from_str(value).expect("header value"),
            );
        }
        headers
    }

    #[test]
    fn only_the_exact_token_authorizes() {
        let token = BearerToken::new(TOKEN).expect("token");
        let valid = format!("Bearer {TOKEN}");
        assert!(token.authorizes(&headers(&[&valid])));
        assert!(token.authorizes(&headers(&[&format!("bearer {TOKEN}")])));

        for values in [
            vec![],
            vec![TOKEN],
            vec!["Bearer "],
            vec!["Bearer 0123456789abcdef0123456789abcdee"],
            vec!["Bearer 0123456789abcdef"],
            vec!["Basic 0123456789abcdef0123456789abcdef"],
            vec![valid.as_str(), valid.as_str()],
        ] {
            assert!(!token.authorizes(&headers(&values)), "{values:?}");
        }
    }

    #[test]
    fn a_weak_token_is_refused_and_not_repeated() {
        for token in ["", "changeme", "0123456789abcdef 0123456789abcdef"] {
            let error = BearerToken::new(token).expect_err("weak token");
            assert!(token.is_empty() || !error.to_string().contains(token), "{error}");
        }
    }

    #[test]
    fn generated_tokens_are_usable_and_differ() {
        let first = BearerToken::generate().expect("token");
        let second = BearerToken::generate().expect("token");
        assert!(BearerToken::new(first.reveal()).is_ok());
        assert_ne!(first.reveal(), second.reveal());
        assert!(!format!("{first:?}").contains(first.reveal()));
    }

    #[test]
    fn only_the_own_origins_are_allowed() {
        let origins = |address: &str| own_origins(address.parse().expect("address"));
        assert_eq!(
            origins("127.0.0.1:3001"),
            ["http://localhost:3001", "http://127.0.0.1:3001", "http://[::1]:3001"]
        );
        assert_eq!(
            origins("127.0.0.2:3001"),
            [
                "http://localhost:3001",
                "http://127.0.0.1:3001",
                "http://[::1]:3001",
                "http://127.0.0.2:3001"
            ]
        );
        assert_eq!(origins("192.168.1.5:3001"), ["http://192.168.1.5:3001"]);
        assert!(origins("0.0.0.0:3001").is_empty());
    }
}
