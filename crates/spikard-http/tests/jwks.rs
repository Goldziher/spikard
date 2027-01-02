//! Tokens verified with the keys of a JWKS URL. A local server serves the key set and counts the requests.

#![cfg(feature = "jwks")]

#[path = "common/problems.rs"]
mod problems;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use futures::future::join_all;
use jsonwebtoken::jwk::Jwk;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, get_current_timestamp};
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JwtAlgorithm, JwtConfig, JwtKeySource, Method, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const EC_PRIVATE: &str = include_str!("data/jwt/ec_p256_private.pem");
const OTHER_EC_PRIVATE: &str = include_str!("data/jwt/other_ec_p256_private.pem");
const RSA_PRIVATE: &str = include_str!("data/jwt/rsa_private.pem");
/// Longer than any test takes.
const NEVER_MS: u64 = 3_600_000;
/// Longer than the shortest refresh interval, 1 ms.
const PAST_INTERVAL: Duration = Duration::from_millis(20);
/// Larger than the 1 MiB that the server reads.
const OVERSIZED_BYTES: usize = 1024 * 1024 + 1;

/// What the key server answers.
#[derive(Clone)]
enum Answer {
    Keys(Vec<Value>),
    Status(StatusCode),
    Redirect,
    Text(String),
}

/// A local server with a key set at `/keys`.
#[derive(Clone)]
struct KeyServer {
    url: String,
    answer: Arc<Mutex<Answer>>,
    requests: Arc<AtomicUsize>,
    redirected: Arc<AtomicUsize>,
}

impl KeyServer {
    async fn start(answer: Answer) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = listener.local_addr().expect("the address");
        let server = Self {
            url: format!("http://{address}/keys"),
            answer: Arc::new(Mutex::new(answer)),
            requests: Arc::default(),
            redirected: Arc::default(),
        };
        let app = axum::Router::new()
            .route("/keys", get(serve_keys))
            .route("/moved", get(serve_moved))
            .with_state(server.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        server
    }

    fn set(&self, answer: Answer) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }

    /// An application that verifies ES256 tokens with the keys of this server.
    fn application(&self, cache_ttl_ms: u64, min_refresh_interval_ms: u64) -> axum_test::TestServer {
        application(JwtKeySource::Jwks {
            url: self.url.clone(),
            cache_ttl_ms: Some(cache_ttl_ms),
            min_refresh_interval_ms: Some(min_refresh_interval_ms),
        })
    }
}

async fn serve_keys(State(server): State<KeyServer>) -> Response {
    server.requests.fetch_add(1, Ordering::SeqCst);
    let answer = server.answer.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match answer {
        Answer::Keys(keys) => axum::Json(json!({ "keys": keys })).into_response(),
        Answer::Status(status) => status.into_response(),
        Answer::Redirect => Redirect::temporary("/moved").into_response(),
        Answer::Text(text) => text.into_response(),
    }
}

async fn serve_moved(State(server): State<KeyServer>) -> Response {
    server.redirected.fetch_add(1, Ordering::SeqCst);
    axum::Json(json!({ "keys": [jwk("key-1", EC_PRIVATE)] })).into_response()
}

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ok")) })
    }
}

fn build(algorithm: JwtAlgorithm, key: JwtKeySource) -> Result<axum::Router, spikard_http::BuildError> {
    let route = Route {
        method: Method::Get,
        path: "/protected".to_string(),
        handler_name: "protected".to_string(),
        ..Route::default()
    };
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig {
            key: Some(key),
            algorithm,
            ..JwtConfig::default()
        }),
        ..ServerConfig::default()
    };
    let handler: Arc<dyn Handler> = Arc::new(OkHandler);
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new())
}

fn application(key: JwtKeySource) -> axum_test::TestServer {
    problems::server(build(JwtAlgorithm::Es256, key).expect("a valid configuration"))
}

fn ec(private: &str) -> EncodingKey {
    EncodingKey::from_ec_pem(private.as_bytes()).expect("an EC private key")
}

/// The public key of a private key, as an entry of a key set.
fn jwk(id: &str, private: &str) -> Value {
    let mut jwk = Jwk::from_encoding_key(&ec(private), Algorithm::ES256).expect("a public key");
    jwk.common.key_id = Some(id.to_string());
    serde_json::to_value(jwk).expect("the key serializes")
}

fn token_with(header: &Header, key: &EncodingKey) -> String {
    let claims = json!({ "sub": "user-1", "exp": get_current_timestamp() + 60 });
    encode(header, &claims, key).expect("the token encodes")
}

fn token(id: &str, private: &str) -> String {
    let header = Header {
        kid: Some(id.to_string()),
        ..Header::new(Algorithm::ES256)
    };
    token_with(&header, &ec(private))
}

async fn status(application: &axum_test::TestServer, token: &str) -> StatusCode {
    application
        .get("/protected")
        .add_header("authorization", format!("Bearer {token}"))
        .await
        .status_code()
}

#[tokio::test]
async fn the_key_id_selects_a_key_and_the_set_is_fetched_once() {
    let keys = vec![jwk("key-1", EC_PRIVATE), jwk("key-2", OTHER_EC_PRIVATE)];
    let server = KeyServer::start(Answer::Keys(keys)).await;
    let application = server.application(NEVER_MS, NEVER_MS);
    assert_eq!(server.requests(), 0, "the set is fetched on first use");

    assert_eq!(status(&application, &token("key-1", EC_PRIVATE)).await, StatusCode::OK);
    assert_eq!(
        status(&application, &token("key-2", OTHER_EC_PRIVATE)).await,
        StatusCode::OK
    );
    assert_eq!(
        status(&application, &token("key-1", OTHER_EC_PRIVATE)).await,
        StatusCode::UNAUTHORIZED,
        "a good signature with the ID of another key"
    );
    assert_eq!(status(&application, &token("key-1", EC_PRIVATE)).await, StatusCode::OK);

    assert_eq!(server.requests(), 1);
}

#[tokio::test]
async fn an_unknown_key_id_fetches_the_set_again() {
    let server = KeyServer::start(Answer::Keys(vec![jwk("key-1", EC_PRIVATE)])).await;
    let application = server.application(NEVER_MS, 1);
    assert_eq!(status(&application, &token("key-1", EC_PRIVATE)).await, StatusCode::OK);

    server.set(Answer::Keys(vec![jwk("key-2", OTHER_EC_PRIVATE)]));
    tokio::time::sleep(PAST_INTERVAL).await;

    assert_eq!(
        status(&application, &token("key-2", OTHER_EC_PRIVATE)).await,
        StatusCode::OK
    );
    assert_eq!(server.requests(), 2);
    assert_eq!(
        status(&application, &token("key-1", EC_PRIVATE)).await,
        StatusCode::UNAUTHORIZED,
        "the issuer removed the key"
    );
}

#[tokio::test]
async fn unknown_key_ids_cannot_cause_more_fetches_than_the_interval_allows() {
    let server = KeyServer::start(Answer::Keys(vec![jwk("key-1", EC_PRIVATE)])).await;
    let application = server.application(NEVER_MS, NEVER_MS);
    let tokens: Vec<_> = (0..20)
        .map(|index| token(&format!("unknown-{index}"), OTHER_EC_PRIVATE))
        .collect();

    let statuses = join_all(tokens.iter().map(|token| status(&application, token))).await;

    assert_eq!(statuses, vec![StatusCode::UNAUTHORIZED; tokens.len()]);
    assert_eq!(server.requests(), 1);
    assert_eq!(status(&application, &token("key-1", EC_PRIVATE)).await, StatusCode::OK);
    assert_eq!(server.requests(), 1);
}

#[tokio::test]
async fn an_old_set_is_fetched_again_and_stays_in_use_when_the_fetch_fails() {
    let server = KeyServer::start(Answer::Keys(vec![jwk("key-1", EC_PRIVATE)])).await;
    let application = server.application(1, 1);
    let token = token("key-1", EC_PRIVATE);
    assert_eq!(status(&application, &token).await, StatusCode::OK);

    for answer in [
        Answer::Status(StatusCode::INTERNAL_SERVER_ERROR),
        Answer::Text("not a key set".to_string()),
        Answer::Text(" ".repeat(OVERSIZED_BYTES)),
        Answer::Redirect,
    ] {
        let before = server.requests();
        server.set(answer);
        tokio::time::sleep(PAST_INTERVAL).await;

        assert_eq!(status(&application, &token).await, StatusCode::OK);
        assert_eq!(server.requests(), before + 1);
    }
    assert_eq!(
        server.redirected.load(Ordering::SeqCst),
        0,
        "redirects are not followed"
    );

    server.set(Answer::Keys(Vec::new()));
    tokio::time::sleep(PAST_INTERVAL).await;
    assert_eq!(
        status(&application, &token).await,
        StatusCode::UNAUTHORIZED,
        "an empty set is an answer, not a failure"
    );
}

#[tokio::test]
async fn a_key_set_over_the_size_limit_is_not_used() {
    let body = json!({ "keys": [jwk("key-1", EC_PRIVATE)], "padding": " ".repeat(OVERSIZED_BYTES) });
    let server = KeyServer::start(Answer::Text(body.to_string())).await;
    let application = server.application(NEVER_MS, NEVER_MS);

    assert_eq!(
        status(&application, &token("key-1", EC_PRIVATE)).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(server.requests(), 1);
}

#[tokio::test]
async fn the_application_starts_before_the_key_server() {
    let server = KeyServer::start(Answer::Status(StatusCode::SERVICE_UNAVAILABLE)).await;
    let application = server.application(NEVER_MS, 1);
    let token = token("key-1", EC_PRIVATE);
    assert_eq!(status(&application, &token).await, StatusCode::UNAUTHORIZED);

    server.set(Answer::Keys(vec![jwk("key-1", EC_PRIVATE)]));
    tokio::time::sleep(PAST_INTERVAL).await;

    assert_eq!(status(&application, &token).await, StatusCode::OK);
}

#[tokio::test]
async fn a_token_that_cannot_match_causes_no_fetch() {
    let server = KeyServer::start(Answer::Keys(vec![jwk("key-1", EC_PRIVATE)])).await;
    let application = server.application(NEVER_MS, NEVER_MS);
    let rsa = EncodingKey::from_rsa_pem(RSA_PRIVATE.as_bytes()).expect("an RSA private key");
    let secret = EncodingKey::from_secret(b"a-test-secret-that-has-32-bytes!").expect("a usable secret");
    let with_id = |algorithm| Header {
        kid: Some("key-1".to_string()),
        ..Header::new(algorithm)
    };

    for token in [
        "not a token".to_string(),
        token_with(&Header::new(Algorithm::ES256), &ec(EC_PRIVATE)),
        token_with(&with_id(Algorithm::RS256), &rsa),
        token_with(&with_id(Algorithm::HS256), &secret),
    ] {
        assert_eq!(status(&application, &token).await, StatusCode::UNAUTHORIZED, "{token}");
    }

    assert_eq!(server.requests(), 0);
}

#[test]
fn a_jwks_setting_that_cannot_work_is_a_startup_error() {
    let source = |url: &str, cache_ttl_ms, min_refresh_interval_ms| JwtKeySource::Jwks {
        url: url.to_string(),
        cache_ttl_ms,
        min_refresh_interval_ms,
    };
    let valid = "https://issuer.example.com/keys";

    for (algorithm, key, expected) in [
        (
            JwtAlgorithm::Hs256,
            source(valid, None, None),
            "server.jwt_auth: algorithm HS256 has no usable key; ",
        ),
        (
            JwtAlgorithm::Es256,
            source("http://issuer.example.com/keys", None, None),
            "server.jwt_auth.key.url: ",
        ),
        (
            JwtAlgorithm::Es256,
            source(valid, Some(0), None),
            "server.jwt_auth.key.cache_ttl_ms: ",
        ),
        (
            JwtAlgorithm::Es256,
            source(valid, None, Some(0)),
            "server.jwt_auth.key.min_refresh_interval_ms: ",
        ),
    ] {
        let error = build(algorithm, key).expect_err(expected);

        assert!(error.to_string().starts_with(expected), "{error}");
    }
    assert!(build(JwtAlgorithm::Es256, source(valid, None, None)).is_ok());
}
