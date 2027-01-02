//! JWT claims, secrets and rejections, checked through a router that is built from the configuration.
//!
//! Each case runs with the setting on the server and with the same setting on the route.

#[path = "common/problems.rs"]
mod problems;

#[path = "common/log_capture.rs"]
mod log_capture;

use axum::http::StatusCode;
use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
use log_capture::CapturedLogs;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JwtAlgorithm, JwtConfig, Method, RequestData, Route, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};

const SECRET: &str = "a-test-secret-that-has-32-bytes!";
const AUDIENCE: &str = "api";
const ISSUER: &str = "https://issuer.example.com";

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

/// Answers with the audiences of the verified token.
struct AudienceHandler;

impl Handler for AudienceHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            Ok(HttpResponse::json(json!(
                request_data.claims().map(|claims| &claims.aud)
            )))
        })
    }
}

/// Where the JWT setting is.
#[derive(Clone, Copy, Debug)]
enum Scope {
    Server,
    Route,
}

const SCOPES: [Scope; 2] = [Scope::Server, Scope::Route];

fn config() -> JwtConfig {
    with_secret(SECRET)
}

fn with_secret(secret: &str) -> JwtConfig {
    JwtConfig::from_secret(secret)
        .with_audience([AUDIENCE])
        .with_issuer(ISSUER)
}

fn build(scope: Scope, jwt: JwtConfig) -> Result<axum::Router, spikard_http::BuildError> {
    LazyLock::force(&LOGS);
    let mut route = Route {
        method: Method::Get,
        path: "/protected".to_string(),
        handler_name: "protected".to_string(),
        ..Route::default()
    };
    let mut config = ServerConfig::default();
    match scope {
        Scope::Server => config.jwt_auth = Some(jwt),
        Scope::Route => route.jwt_auth = Some(jwt),
    }
    let handler: Arc<dyn Handler> = Arc::new(AudienceHandler);
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new())
}

fn token(claims: &Value) -> String {
    let key = EncodingKey::from_secret(SECRET.as_bytes()).expect("a usable secret");
    encode(&Header::default(), claims, &key).expect("the token encodes")
}

/// The claims of an accepted token.
fn valid_claims() -> Value {
    json!({
        "sub": "user-1",
        "exp": get_current_timestamp() + 60,
        "aud": [AUDIENCE],
        "iss": ISSUER,
    })
}

fn without(claim: &str) -> Value {
    let mut claims = valid_claims();
    claims
        .as_object_mut()
        .expect("an object")
        .remove(claim)
        .expect("the claim is set");
    claims
}

async fn get(scope: Scope, authorization: Option<&str>, request_id: &str) -> axum_test::TestResponse {
    let server = problems::server(build(scope, config()).expect("a valid configuration"));
    let mut request = server.get("/protected").add_header("x-request-id", request_id);
    if let Some(authorization) = authorization {
        request = request.add_header("authorization", authorization);
    }
    request.await
}

/// Send a token that must be rejected, and return the reason in the log.
async fn rejection_reason(scope: Scope, authorization: Option<&str>, request_id: &str) -> String {
    let request_id = format!("{request_id}-{scope:?}");
    let response = get(scope, authorization, &request_id).await;

    assert_eq!(response.status_code(), StatusCode::UNAUTHORIZED, "{request_id}");
    let events: Vec<_> = LOGS
        .events()
        .into_iter()
        .filter(|event| event.field("request_id") == Some(request_id.as_str()))
        .collect();
    assert_eq!(events.len(), 1, "{request_id}: {events:?}");
    events[0].field("reason").expect("a reason").to_string()
}

#[tokio::test]
async fn a_token_without_a_configured_claim_is_rejected() {
    for scope in SCOPES {
        for (claim, expected) in [
            ("aud", "the token has no usable `aud` claim"),
            ("iss", "the token has no usable `iss` claim"),
        ] {
            let authorization = format!("Bearer {}", token(&without(claim)));

            let reason = rejection_reason(scope, Some(&authorization), &format!("missing-{claim}")).await;

            assert_eq!(reason, expected, "{scope:?}");
        }
    }
}

#[tokio::test]
async fn an_audience_may_be_a_string_or_an_array() {
    for scope in SCOPES {
        for (audience, expected) in [
            (json!(AUDIENCE), json!([AUDIENCE])),
            (json!([AUDIENCE]), json!([AUDIENCE])),
            (json!(["other", AUDIENCE]), json!(["other", AUDIENCE])),
        ] {
            let mut claims = valid_claims();
            claims["aud"] = audience;

            let response = get(scope, Some(&format!("Bearer {}", token(&claims))), "accepted").await;

            assert_eq!(response.status_code(), StatusCode::OK, "{scope:?} {claims}");
            let seen: Value = serde_json::from_str(&response.text()).expect("the audiences");
            assert_eq!(seen, expected, "{scope:?}");
        }
    }
}

#[tokio::test]
async fn an_audience_string_that_is_not_configured_is_rejected() {
    for scope in SCOPES {
        let mut claims = valid_claims();
        claims["aud"] = json!("other");
        let authorization = format!("Bearer {}", token(&claims));

        let reason = rejection_reason(scope, Some(&authorization), "other-audience").await;

        assert_eq!(reason, "the audience of the token is not accepted", "{scope:?}");
    }
}

#[test]
fn a_secret_below_32_bytes_is_a_startup_error() {
    for (scope, field) in [
        (Scope::Server, "server.jwt_auth.key.secret"),
        (Scope::Route, "routes[GET /protected].jwt_auth.key.secret"),
    ] {
        for length in [0, 31] {
            let error = build(scope, with_secret(&"k".repeat(length))).expect_err("a weak secret");

            assert_eq!(
                error.to_string(),
                format!("{field}: the HMAC secret has {length} bytes; use at least 32 bytes")
            );
        }
        assert!(build(scope, with_secret(&"k".repeat(32))).is_ok(), "{scope:?}");
    }
}

#[test]
fn an_algorithm_without_a_usable_key_is_a_startup_error() {
    for (scope, field) in [
        (Scope::Server, "server.jwt_auth"),
        (Scope::Route, "routes[GET /protected].jwt_auth"),
    ] {
        let error = build(scope, config().with_algorithm(JwtAlgorithm::Rs256)).expect_err("a shared secret for RS256");

        let expected = format!("{field}: algorithm RS256 has no usable key; ");
        assert!(error.to_string().starts_with(&expected), "{error}");
    }
}

#[tokio::test]
async fn every_rejection_has_the_same_response() {
    let mut other_issuer = valid_claims();
    other_issuer["iss"] = json!("https://other.example.com");
    let mut other_audience = valid_claims();
    other_audience["aud"] = json!(["other"]);
    let mut wrong_type = valid_claims();
    wrong_type["aud"] = json!(7);
    let mut expired = valid_claims();
    expired["exp"] = json!(1);
    let bearer = |claims: &Value| Some(format!("Bearer {}", token(claims)));
    let valid = token(&valid_claims());

    let cases = [
        ("no-header", None),
        ("other-scheme", Some(format!("Basic {valid}"))),
        ("two-parts", Some("Bearer invalid.token".to_string())),
        ("bad-signature", Some(format!("Bearer {valid}AAAA"))),
        ("other-issuer", bearer(&other_issuer)),
        ("other-audience", bearer(&other_audience)),
        ("wrong-type", bearer(&wrong_type)),
        ("expired", bearer(&expired)),
        ("no-audience", bearer(&without("aud"))),
        ("no-expiry", bearer(&without("exp"))),
    ];

    for scope in SCOPES {
        for (name, authorization) in &cases {
            let response = get(scope, authorization.as_deref(), name).await;

            assert_eq!(response.status_code(), StatusCode::UNAUTHORIZED, "{scope:?} {name}");
            let headers = response.headers();
            assert_eq!(headers["www-authenticate"], "Bearer", "{scope:?} {name}");
            assert_eq!(
                headers["content-type"], "application/problem+json; charset=utf-8",
                "{scope:?} {name}"
            );
            let body: Value = serde_json::from_str(&response.text()).expect("a problem");
            assert_eq!(
                body,
                json!({
                    "type": "https://goldziher.github.io/spikard/errors/unauthorized",
                    "title": "Unauthorized",
                    "status": 401,
                    "detail": "The credentials are missing or invalid",
                    "code": "unauthorized",
                }),
                "{scope:?} {name}"
            );
        }
    }
}

#[tokio::test]
async fn the_log_has_the_reason_but_not_the_token() {
    for scope in SCOPES {
        let mut claims = valid_claims();
        claims["aud"] = json!({"marker": "claim-value"});
        let token = token(&claims);

        let reason = rejection_reason(scope, Some(&format!("Bearer {token}")), "logged-reason").await;

        assert_eq!(reason, "the token is malformed", "{scope:?}");
        for event in LOGS.events() {
            assert!(
                event
                    .fields
                    .values()
                    .all(|value| !value.contains(&token) && !value.contains("claim-value")),
                "{event:?}"
            );
        }
    }
}
