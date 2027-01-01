//! The configurations that ADR 0030 rejects, each with an error that names the setting and the fix.
//!
//! They stop the build of the application, before a socket is bound. The exception is `field_unsupported_by_binding`: it
//! tests the check alone, which no binding calls yet.

#![allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]

#[path = "common/log_capture.rs"]
mod log_capture;

use log_capture::CapturedLogs;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    AuthorizationConfig, BackgroundTaskConfig, BuildError, ConfigError, CorsConfig, Error, EventStream, Handler,
    HandlerResult, HttpResponse, JwtAlgorithm, JwtConfig, RequestData, Route, RouteMetadata, ServerConfig, SseConfig,
    SseContext, SseRoute, WebSocketConfig, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute,
    WebSocketSender,
};
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::Arc;
use tracing::Level;

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ok")) })
    }
}

struct Silent;

impl WebSocketHandler for Silent {
    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

fn route() -> Route {
    Route {
        path: "/orders".to_string(),
        handler_name: "orders".to_string(),
        ..Route::default()
    }
}

fn build(config: ServerConfig, route: Route) -> Result<(), BuildError> {
    let mut builder = RouterBuilder::new(config);
    builder.route(route, RouteMetadata::default(), Arc::new(OkHandler))?;
    builder.build().map(|_| ())
}

/// The error for `change` on top of the default, after a check that the development settings do not allow it either.
fn rejection(change: impl Fn(ServerConfig) -> ServerConfig, route: &Route) -> ConfigError {
    let [error, in_development] = [ServerConfig::default(), ServerConfig::development()].map(|preset| {
        match build(change(preset), route.clone()).expect_err("the configuration is rejected") {
            BuildError::Config(error) => error,
            other => panic!("not an error of the configuration: {other}"),
        }
    });
    assert_eq!(in_development.to_string(), error.to_string());
    error
}

fn with_jwt(jwt_auth: JwtConfig) -> impl Fn(ServerConfig) -> ServerConfig {
    move |preset| ServerConfig {
        jwt_auth: Some(jwt_auth.clone()),
        ..preset
    }
}

#[test]
fn undefined_auth_scheme() {
    let route = Route {
        authorization: Some(AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..AuthorizationConfig::default()
        }),
        ..route()
    };

    let error = rejection(|preset| preset, &route);

    assert!(matches!(error, ConfigError::UndefinedAuthScheme { .. }), "{error:?}");
    assert_eq!(
        error.to_string(),
        "route GET /orders requires auth scheme `jwt_auth`, which is not defined; define it or remove it from the route"
    );
}

#[test]
fn algorithm_without_usable_key() {
    let error = rejection(
        with_jwt(JwtConfig::default().with_algorithm(JwtAlgorithm::Rs256)),
        &route(),
    );

    assert!(matches!(error, ConfigError::UnusableJwtKey { .. }), "{error:?}");
    assert_eq!(
        error.to_string(),
        "server.jwt_auth: algorithm RS256 has no usable key; set `key` to a shared secret, a public key or a JWKS URL"
    );
}

#[test]
fn secret_below_minimum() {
    let error = rejection(
        with_jwt(JwtConfig::from_secret("a-secret-that-has-only-31-bytes")),
        &route(),
    );

    assert!(
        matches!(
            error,
            ConfigError::WeakSecret {
                actual: 31,
                minimum: 32,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "server.jwt_auth.key.secret: the HMAC secret has 31 bytes; use at least 32 bytes"
    );
}

#[test]
fn wildcard_origin_with_credentials() {
    let route = Route {
        cors: Some(CorsConfig {
            allowed_origins: vec!["*".to_string()],
            allow_credentials: Some(true),
            ..CorsConfig::default()
        }),
        ..route()
    };

    let error = rejection(|preset| preset, &route);

    assert!(matches!(error, ConfigError::ForbiddenCorsPolicy { .. }), "{error:?}");
    assert_eq!(
        error.to_string(),
        "routes[GET /orders].cors: a wildcard origin cannot be combined with credentials; list the allowed origins"
    );
}

/// The queue would panic for this size.
#[test]
fn background_queue_without_a_place() {
    let error = rejection(
        |preset| ServerConfig {
            background_tasks: BackgroundTaskConfig {
                enabled: true,
                max_queue_size: 0,
                ..BackgroundTaskConfig::default()
            },
            ..preset
        },
        &route(),
    );

    assert!(
        matches!(&error, ConfigError::InvalidValue { field, .. } if field == "background_tasks.max_queue_size"),
        "{error:?}"
    );
}

#[test]
fn field_unsupported_by_binding() {
    let config = ServerConfig {
        max_connections: Some(100),
        ..ServerConfig::default()
    };

    let error = config
        .validate_for_runtime("WebAssembly", &["static_files", "max_connections"])
        .expect_err("the runtime has no listener");

    assert!(matches!(error, ConfigError::UnsupportedField { .. }), "{error:?}");
    assert_eq!(
        error.to_string(),
        "max_connections is not supported by the WebAssembly runtime; remove it"
    );
}

#[tokio::test]
async fn the_development_settings_are_logged_when_the_application_is_built() {
    const WARNING: &str = "the server uses the settings for development; do not let others reach it";
    let logs = CapturedLogs::install_globally();

    build(ServerConfig::development(), route()).expect("the development settings are valid");

    let warning = logs.wait_for(|event| event.has_message(WARNING)).await;
    assert_eq!(warning.level, Level::WARN);
}

#[test]
fn settings_of_a_connection_route_that_cannot_work() {
    let mut events = RouterBuilder::new(ServerConfig::default());
    events.sse(
        SseRoute::new("/events", |_: SseContext| async {
            Ok(EventStream::channel(NonZeroUsize::MIN).1)
        })
        .config(SseConfig {
            keep_alive_text: Some("two\nlines".to_string()),
            ..SseConfig::default()
        }),
    );
    let mut socket = RouterBuilder::new(ServerConfig::default());
    socket.websocket(
        WebSocketRoute::new("/rooms/{id:uuid}", |_: WebSocketContext| async { Ok(Silent) }).config(WebSocketConfig {
            send_buffer: Some(0),
            ..WebSocketConfig::default()
        }),
    );

    for (builder, expected) in [
        (events, "routes[/events].sse.keep_alive_text"),
        (socket, "routes[/rooms/{id}].websocket.send_buffer"),
    ] {
        let error = builder.build().map(drop).expect_err(expected);

        assert!(
            matches!(&error, BuildError::Config(ConfigError::InvalidValue { field, .. }) if field == expected),
            "{error}"
        );
    }
}
