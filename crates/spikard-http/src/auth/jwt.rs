//! Verification of bearer tokens.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{Validation, decode};
use std::sync::Arc;

use super::keys::{self, KeyProvider};
use super::{BEARER_CHALLENGE, Claims, unauthorized};
use crate::{ConfigError, Error, JwtConfig};

/// Why a request has no verified token. The reason is for the log; the client does not receive it.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum JwtRejection {
    /// The request has no `Authorization` header, or its value is not text.
    #[error("the request has no readable Authorization header")]
    MissingHeader,
    /// The header uses another authentication scheme.
    #[error("the Authorization header does not use the Bearer scheme")]
    NotBearer,
    /// The token is not a JWT, or a claim has an unexpected type.
    #[error("the token is malformed")]
    Malformed,
    /// The header of the token names an algorithm that is not the configured one.
    #[error("the token uses an algorithm that is not configured")]
    WrongAlgorithm,
    /// The signature does not match the token.
    #[error("the signature is invalid")]
    InvalidSignature,
    /// The time in `exp` is in the past.
    #[error("the token has expired")]
    Expired,
    /// The time in `nbf` is in the future.
    #[error("the token is not valid yet")]
    NotYetValid,
    /// No value of `aud` is a configured audience.
    #[error("the audience of the token is not accepted")]
    WrongAudience,
    /// The value of `iss` is not the configured issuer.
    #[error("the issuer of the token is not accepted")]
    WrongIssuer,
    /// The token has no value for a required claim.
    #[error("the token has no usable `{0}` claim")]
    MissingClaim(String),
    /// The keys have IDs, and the header of the token does not name one.
    #[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
    #[error("the token has no `kid`, which a JWKS key source needs")]
    MissingKeyId,
    /// The key set has no usable key with the ID in the token, or it could not be fetched.
    #[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
    #[error("no usable key of the JWKS has the `kid` of the token")]
    UnknownKeyId,
    /// The library rejected the token for another reason.
    #[error("the token could not be verified")]
    Unverifiable,
}

// ~keep Do not put the text of the library error in a reason: for a claim of the wrong type it quotes the value.
impl From<&ErrorKind> for JwtRejection {
    fn from(kind: &ErrorKind) -> Self {
        match kind {
            ErrorKind::InvalidToken | ErrorKind::Base64(_) | ErrorKind::Json(_) | ErrorKind::Utf8(_) => Self::Malformed,
            ErrorKind::InvalidAlgorithm => Self::WrongAlgorithm,
            ErrorKind::InvalidSignature => Self::InvalidSignature,
            ErrorKind::ExpiredSignature => Self::Expired,
            ErrorKind::ImmatureSignature => Self::NotYetValid,
            ErrorKind::InvalidAudience => Self::WrongAudience,
            ErrorKind::InvalidIssuer => Self::WrongIssuer,
            ErrorKind::MissingRequiredClaim(claim) | ErrorKind::InvalidClaimFormat(claim) => {
                Self::MissingClaim(claim.clone())
            }
            _ => Self::Unverifiable,
        }
    }
}

/// The keys and the rules of one JWT configuration. Built once, with the router.
#[derive(Debug)]
pub(crate) struct JwtVerifier {
    validation: Validation,
    keys: KeyProvider,
}

impl JwtVerifier {
    /// Check a configuration and prepare its key source. `field` is the path of the setting, for the error message.
    pub(crate) fn from_config(field: &str, config: &JwtConfig) -> Result<Self, ConfigError> {
        let algorithm = keys::signature_algorithm(config.algorithm);
        let keys = KeyProvider::new(field, algorithm, config.key.as_ref())?;

        let mut validation = Validation::new(algorithm);
        validation.leeway = config.leeway_secs;
        validation.validate_nbf = true;

        // ~keep `set_audience` and `set_issuer` check a claim only when the token has it.
        let mut required = vec!["exp"];
        if config.audience.is_empty() {
            // ~keep Without this, the library rejects every token that names an audience.
            validation.validate_aud = false;
        } else {
            if config.audience.iter().any(String::is_empty) {
                return Err(ConfigError::InvalidValue {
                    field: format!("{field}.audience"),
                    reason: "an empty audience matches no token; name the audience or remove the entry".to_string(),
                });
            }
            validation.set_audience(&config.audience);
            required.push("aud");
        }
        if let Some(issuer) = &config.issuer {
            if issuer.is_empty() {
                return Err(ConfigError::InvalidValue {
                    field: format!("{field}.issuer"),
                    reason: "an empty issuer matches no token; name the issuer or remove the setting".to_string(),
                });
            }
            validation.set_issuer(std::slice::from_ref(issuer));
            required.push("iss");
        }
        validation.set_required_spec_claims(&required);

        Ok(Self { validation, keys })
    }

    /// Verify the signature and the claims of a token.
    pub(crate) async fn verify(&self, token: &str) -> Result<Claims, JwtRejection> {
        let key = self.keys.key_for(token).await?;
        decode::<Claims>(token, &key, &self.validation)
            .map(|data| data.claims)
            .map_err(|error| JwtRejection::from(error.kind()))
    }

    /// Verify the bearer token in the headers of a request.
    ///
    /// The reason of a rejection is logged with the ID of the request.
    pub(crate) async fn authenticate(&self, headers: &HeaderMap) -> Result<Claims, Error> {
        let verified = match bearer_token(headers) {
            Ok(token) => self.verify(token).await,
            Err(rejection) => Err(rejection),
        };
        verified.map_err(|rejection| {
            tracing::info!(
                request_id = headers.get("x-request-id").and_then(|id| id.to_str().ok()),
                reason = %rejection,
                "JWT authentication failed"
            );
            unauthorized(BEARER_CHALLENGE, rejection.to_string())
        })
    }
}

/// Verify the bearer token of a request and put its [`Claims`] in the extensions of the request.
///
/// Every rejection gets the same 401 problem, so the response does not tell which check failed or what the server
/// expects. The reason is logged with the ID of the request.
pub(crate) async fn jwt_auth_middleware(
    State(verifier): State<Arc<JwtVerifier>>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    match verifier.authenticate(&parts.headers).await {
        Ok(claims) => {
            parts.extensions.insert(claims);
            next.run(Request::from_parts(parts, body)).await
        }
        Err(error) => error.into_axum(),
    }
}

fn bearer_token(headers: &HeaderMap) -> Result<&str, JwtRejection> {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .ok_or(JwtRejection::MissingHeader)?
        .strip_prefix("Bearer ")
        .ok_or(JwtRejection::NotBearer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JwtAlgorithm;
    use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
    use serde_json::{Value, json};

    const SECRET: &str = "a-test-secret-that-has-32-bytes!";

    fn config() -> JwtConfig {
        JwtConfig::from_secret(SECRET)
    }

    async fn verify(config: &JwtConfig, claims: &Value) -> Result<Claims, JwtRejection> {
        let key = EncodingKey::from_secret(SECRET.as_bytes()).expect("a usable secret");
        let token = encode(&Header::default(), claims, &key).expect("the token encodes");
        JwtVerifier::from_config("server.jwt_auth", config)
            .expect("a valid configuration")
            .verify(&token)
            .await
    }

    #[tokio::test]
    async fn each_failed_check_has_its_own_reason() {
        let now = get_current_timestamp();
        let checked = config().with_audience(["api"]).with_issuer("issuer");
        let cases = [
            (
                json!({"aud": "api", "iss": "issuer", "exp": now - 60}),
                JwtRejection::Expired,
            ),
            (
                json!({"aud": "api", "iss": "issuer", "exp": now + 60, "nbf": now + 30}),
                JwtRejection::NotYetValid,
            ),
            (
                json!({"aud": "other", "iss": "issuer", "exp": now + 60}),
                JwtRejection::WrongAudience,
            ),
            (
                json!({"aud": [], "iss": "issuer", "exp": now + 60}),
                JwtRejection::WrongAudience,
            ),
            (
                json!({"aud": "api", "iss": "other", "exp": now + 60}),
                JwtRejection::WrongIssuer,
            ),
            (
                json!({"iss": "issuer", "exp": now + 60}),
                JwtRejection::MissingClaim("aud".to_string()),
            ),
            (
                json!({"aud": null, "iss": "issuer", "exp": now + 60}),
                JwtRejection::MissingClaim("aud".to_string()),
            ),
            (
                json!({"aud": "api", "exp": now + 60}),
                JwtRejection::MissingClaim("iss".to_string()),
            ),
            (json!({"aud": "api", "iss": "issuer"}), JwtRejection::Malformed),
            (
                json!({"aud": 7, "iss": "issuer", "exp": now + 60}),
                JwtRejection::Malformed,
            ),
        ];

        for (mut claims, expected) in cases {
            claims["sub"] = json!("user-1");
            assert_eq!(
                verify(&checked, &claims).await.expect_err("rejected"),
                expected,
                "{claims}"
            );
        }
    }

    #[tokio::test]
    async fn a_token_with_another_algorithm_is_rejected() {
        let key = EncodingKey::from_secret(SECRET.as_bytes()).expect("a usable secret");
        let claims = json!({"sub": "user-1", "exp": get_current_timestamp() + 60});
        let token = encode(&Header::new(jsonwebtoken::Algorithm::HS512), &claims, &key).expect("the token encodes");
        let verifier = JwtVerifier::from_config("server.jwt_auth", &config()).expect("a valid configuration");

        assert_eq!(
            verifier.verify(&token).await.expect_err("rejected"),
            JwtRejection::WrongAlgorithm
        );
    }

    /// A fixture has a fixed expiry time, so it cannot show that the leeway accepts a token.
    #[tokio::test]
    async fn the_leeway_applies_to_the_expiry_and_not_before_times() {
        let now = get_current_timestamp();
        for claims in [
            json!({"sub": "user-1", "exp": now - 30}),
            json!({"sub": "user-1", "exp": now + 600, "nbf": now + 30}),
        ] {
            assert!(verify(&config(), &claims).await.is_err(), "{claims}");
            assert!(
                verify(&config().with_leeway_secs(300), &claims).await.is_ok(),
                "{claims}"
            );
        }
    }

    #[tokio::test]
    async fn an_audience_is_not_checked_when_none_is_configured() {
        let claims = json!({"sub": "user-1", "aud": "api", "exp": get_current_timestamp() + 60});

        let verified = verify(&config(), &claims).await.expect("the token is accepted");

        assert_eq!(verified.aud, ["api"]);
    }

    #[test]
    fn an_empty_audience_entry_or_issuer_is_an_invalid_setting() {
        let cases = [
            (config().with_audience([""]), "server.jwt_auth.audience"),
            (config().with_audience(["api", ""]), "server.jwt_auth.audience"),
            (config().with_issuer(""), "server.jwt_auth.issuer"),
        ];

        for (config, expected) in cases {
            let error = JwtVerifier::from_config("server.jwt_auth", &config).expect_err(expected);

            assert!(
                matches!(&error, ConfigError::InvalidValue { field, .. } if field == expected),
                "{error:?}"
            );
        }
    }

    #[test]
    fn every_algorithm_is_mapped_to_the_one_of_the_same_name() {
        for algorithm in [
            JwtAlgorithm::Hs256,
            JwtAlgorithm::Hs384,
            JwtAlgorithm::Hs512,
            JwtAlgorithm::Rs256,
            JwtAlgorithm::Rs384,
            JwtAlgorithm::Rs512,
            JwtAlgorithm::Ps256,
            JwtAlgorithm::Ps384,
            JwtAlgorithm::Ps512,
            JwtAlgorithm::Es256,
            JwtAlgorithm::Es384,
            JwtAlgorithm::EdDsa,
        ] {
            assert_eq!(
                format!("{:?}", keys::signature_algorithm(algorithm)),
                algorithm.as_str()
            );
        }
    }

    #[test]
    fn a_verifier_does_not_show_its_secret() {
        let verifier = JwtVerifier::from_config("server.jwt_auth", &config()).expect("a valid configuration");
        let bytes = format!("{:?}", SECRET.as_bytes());

        let shown = format!("{verifier:?}");

        assert!(!shown.contains(SECRET), "{shown}");
        assert!(!shown.contains(&bytes), "{shown}");
    }
}
