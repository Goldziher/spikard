//! Tokens with an asymmetric signature, verified with a PEM public key through a router that is built from the
//! configuration.
//!
//! Each case runs with the setting on the server and with the same setting on the route.

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, get_current_timestamp};
use serde_json::json;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JwtAlgorithm, JwtConfig, JwtKeySource, Method, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const RSA_PRIVATE: &str = include_str!("data/jwt/rsa_private.pem");
const RSA_PUBLIC: &str = include_str!("data/jwt/rsa_public.pem");
const OTHER_RSA_PRIVATE: &str = include_str!("data/jwt/other_rsa_private.pem");
const EC_P256_PRIVATE: &str = include_str!("data/jwt/ec_p256_private.pem");
const EC_P256_PUBLIC: &str = include_str!("data/jwt/ec_p256_public.pem");
const OTHER_EC_P256_PRIVATE: &str = include_str!("data/jwt/other_ec_p256_private.pem");
const EC_P384_PRIVATE: &str = include_str!("data/jwt/ec_p384_private.pem");
const EC_P384_PUBLIC: &str = include_str!("data/jwt/ec_p384_public.pem");
const ED25519_PRIVATE: &str = include_str!("data/jwt/ed25519_private.pem");
const ED25519_PUBLIC: &str = include_str!("data/jwt/ed25519_public.pem");

/// Answers with the subject of the verified token.
struct SubjectHandler;

impl Handler for SubjectHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        let subject = request_data
            .claims()
            .map_or_else(String::new, |claims| claims.sub.clone());
        Box::pin(async move { Ok(HttpResponse::text(subject)) })
    }
}

/// Where the JWT setting is.
#[derive(Clone, Copy, Debug)]
enum Scope {
    Server,
    Route,
}

const SCOPES: [Scope; 2] = [Scope::Server, Scope::Route];

fn build(scope: Scope, algorithm: JwtAlgorithm, key: JwtKeySource) -> Result<axum::Router, spikard_http::BuildError> {
    let mut route = Route {
        method: Method::Get,
        path: "/protected".to_string(),
        handler_name: "protected".to_string(),
        ..Route::default()
    };
    let mut config = ServerConfig::default();
    let jwt = JwtConfig {
        key: Some(key),
        algorithm,
        ..JwtConfig::default()
    };
    match scope {
        Scope::Server => config.jwt_auth = Some(jwt),
        Scope::Route => route.jwt_auth = Some(jwt),
    }
    let handler: Arc<dyn Handler> = Arc::new(SubjectHandler);
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new())
}

fn pem(text: &str) -> JwtKeySource {
    JwtKeySource::PublicKeyPem { pem: text.to_string() }
}

fn rsa(private: &str) -> EncodingKey {
    EncodingKey::from_rsa_pem(private.as_bytes()).expect("an RSA private key")
}

fn ec(private: &str) -> EncodingKey {
    EncodingKey::from_ec_pem(private.as_bytes()).expect("an EC private key")
}

fn token(algorithm: Algorithm, key: &EncodingKey) -> String {
    let claims = json!({ "sub": "user-1", "exp": get_current_timestamp() + 60 });
    encode(&Header::new(algorithm), &claims, key).expect("the token encodes")
}

async fn get(scope: Scope, algorithm: JwtAlgorithm, public: &str, token: &str) -> axum_test::TestResponse {
    let router = build(scope, algorithm, pem(public)).expect("a valid configuration");
    problems::server(router)
        .get("/protected")
        .add_header("authorization", format!("Bearer {token}"))
        .await
}

#[tokio::test]
async fn a_token_verifies_against_the_public_key() {
    let ed25519 = EncodingKey::from_ed_pem(ED25519_PRIVATE.as_bytes()).expect("an Ed25519 private key");
    let cases = [
        (JwtAlgorithm::Rs256, Algorithm::RS256, rsa(RSA_PRIVATE), RSA_PUBLIC),
        (JwtAlgorithm::Rs384, Algorithm::RS384, rsa(RSA_PRIVATE), RSA_PUBLIC),
        (JwtAlgorithm::Rs512, Algorithm::RS512, rsa(RSA_PRIVATE), RSA_PUBLIC),
        (JwtAlgorithm::Ps256, Algorithm::PS256, rsa(RSA_PRIVATE), RSA_PUBLIC),
        (JwtAlgorithm::Ps384, Algorithm::PS384, rsa(RSA_PRIVATE), RSA_PUBLIC),
        (JwtAlgorithm::Ps512, Algorithm::PS512, rsa(RSA_PRIVATE), RSA_PUBLIC),
        (
            JwtAlgorithm::Es256,
            Algorithm::ES256,
            ec(EC_P256_PRIVATE),
            EC_P256_PUBLIC,
        ),
        (
            JwtAlgorithm::Es384,
            Algorithm::ES384,
            ec(EC_P384_PRIVATE),
            EC_P384_PUBLIC,
        ),
        (JwtAlgorithm::EdDsa, Algorithm::EdDSA, ed25519, ED25519_PUBLIC),
    ];

    for scope in SCOPES {
        for (configured, algorithm, private, public) in &cases {
            let response = get(scope, *configured, public, &token(*algorithm, private)).await;

            assert_eq!(response.status_code(), StatusCode::OK, "{scope:?} {configured:?}");
            assert_eq!(response.text(), "user-1", "{scope:?} {configured:?}");
        }
    }
}

#[tokio::test]
async fn a_token_from_another_key_is_rejected() {
    let cases = [
        (
            JwtAlgorithm::Rs256,
            Algorithm::RS256,
            rsa(OTHER_RSA_PRIVATE),
            RSA_PUBLIC,
        ),
        (
            JwtAlgorithm::Ps256,
            Algorithm::PS256,
            rsa(OTHER_RSA_PRIVATE),
            RSA_PUBLIC,
        ),
        (
            JwtAlgorithm::Es256,
            Algorithm::ES256,
            ec(OTHER_EC_P256_PRIVATE),
            EC_P256_PUBLIC,
        ),
    ];

    for scope in SCOPES {
        for (configured, algorithm, private, public) in &cases {
            let response = get(scope, *configured, public, &token(*algorithm, private)).await;

            assert_eq!(
                response.status_code(),
                StatusCode::UNAUTHORIZED,
                "{scope:?} {configured:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_token_with_another_algorithm_is_rejected() {
    // An attacker knows the public key, and may use its text as an HMAC secret.
    let public_as_secret = EncodingKey::from_secret(RSA_PUBLIC.as_bytes()).expect("a usable secret");
    let cases = [
        token(Algorithm::HS256, &public_as_secret),
        token(Algorithm::PS256, &rsa(RSA_PRIVATE)),
        token(Algorithm::RS512, &rsa(RSA_PRIVATE)),
    ];

    for scope in SCOPES {
        for token in &cases {
            let response = get(scope, JwtAlgorithm::Rs256, RSA_PUBLIC, token).await;

            assert_eq!(response.status_code(), StatusCode::UNAUTHORIZED, "{scope:?} {token}");
        }
    }
}

#[test]
fn a_key_source_that_cannot_verify_the_algorithm_is_a_startup_error() {
    let secret = || JwtKeySource::Secret {
        secret: "k".repeat(64).into(),
    };
    let cases = [
        (JwtAlgorithm::Rs256, secret()),
        (JwtAlgorithm::Ps256, secret()),
        (JwtAlgorithm::Es256, secret()),
        (JwtAlgorithm::EdDsa, secret()),
        (JwtAlgorithm::Hs256, pem(RSA_PUBLIC)),
        (JwtAlgorithm::Rs256, pem(EC_P256_PUBLIC)),
        (JwtAlgorithm::Es256, pem(RSA_PUBLIC)),
        (JwtAlgorithm::Es256, pem(EC_P384_PUBLIC)),
        (JwtAlgorithm::Rs256, pem(RSA_PRIVATE)),
        (JwtAlgorithm::Rs256, pem("not a key")),
    ];

    for (scope, field) in [
        (Scope::Server, "server.jwt_auth"),
        (Scope::Route, "routes[GET /protected].jwt_auth"),
    ] {
        for (algorithm, key) in &cases {
            let error = build(scope, *algorithm, key.clone()).expect_err(algorithm.as_str());

            let expected = format!("{field}: algorithm {} has no usable key; ", algorithm.as_str());
            assert!(error.to_string().starts_with(&expected), "{error}");
        }
    }
}
