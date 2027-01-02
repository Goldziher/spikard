//! A WebSocket route refuses foreign origins, too many connections, and frames and messages over their limits.

#[path = "common/problems.rs"]
mod problems;

#[path = "common/raw_http.rs"]
mod raw_http;

use axum::Router;
use axum_test::{TestServer, TestServerConfig, TestWebSocket, Transport, WsMessage};
use raw_http::{Connection, open_until, serve};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    BuildError, ConfigError, CorsConfig, Error, ServerConfig, WebSocketConfig, WebSocketContext, WebSocketHandler,
    WebSocketHandlerFactory, WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tungstenite::protocol::frame::{
    Frame,
    coding::{CloseCode, Data, OpCode},
};

const KIB: usize = 1024;
const FRAME_LIMIT: usize = 64 * KIB;
const MESSAGE_LIMIT: usize = 1024 * KIB;

struct Echo;

impl WebSocketHandler for Echo {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

fn echo(path: &'static str) -> WebSocketRoute<impl WebSocketHandlerFactory> {
    WebSocketRoute::new(path, |_: WebSocketContext| async { Ok(Echo) })
}

fn server_with(websocket: WebSocketConfig) -> ServerConfig {
    ServerConfig {
        websocket,
        ..ServerConfig::default()
    }
}

fn build<F: WebSocketHandlerFactory>(config: ServerConfig, route: WebSocketRoute<F>) -> Result<Router, BuildError> {
    let mut builder = RouterBuilder::new(config);
    builder.websocket(route);
    Ok(builder.build()?.into_router())
}

fn router<F: WebSocketHandlerFactory>(config: ServerConfig, route: WebSocketRoute<F>) -> Router {
    build(config, route).expect("a valid application")
}

fn default_router() -> Router {
    router(ServerConfig::default(), echo("/ws"))
}

fn allowing(origin: &str) -> WebSocketConfig {
    WebSocketConfig {
        allowed_origins: Some(vec![origin.to_string()]),
        ..WebSocketConfig::default()
    }
}

fn cors_for(origin: &str) -> CorsConfig {
    CorsConfig {
        allowed_origins: vec![origin.to_string()],
        ..CorsConfig::default()
    }
}

fn at_most(max_connections: u32) -> WebSocketConfig {
    WebSocketConfig {
        max_connections: Some(max_connections),
        ..WebSocketConfig::default()
    }
}

async fn connect(router: Router) -> (TestServer, TestWebSocket) {
    let server = TestServer::new_with_config(
        router,
        TestServerConfig {
            transport: Some(Transport::HttpRandomPort),
            ..TestServerConfig::default()
        },
    );
    let socket = server.get_websocket("/ws").await.into_websocket().await;
    (server, socket)
}

/// Send one binary message of `size` bytes in frames of at most `FRAME_LIMIT` bytes.
async fn send_fragmented(socket: &mut TestWebSocket, size: usize) {
    let mut remaining = size;
    let mut kind = Data::Binary;
    while remaining > 0 {
        let length = remaining.min(FRAME_LIMIT);
        remaining -= length;
        let frame = Frame::message(vec![0; length], OpCode::Data(kind), remaining == 0);
        socket.send_message(WsMessage::Frame(frame)).await;
        kind = Data::Continue;
    }
}

async fn assert_closed_as_too_big(socket: &mut TestWebSocket) {
    match socket.receive_message().await {
        WsMessage::Close(Some(frame)) => assert_eq!(frame.code, CloseCode::Size),
        other => panic!("expected a close frame, got {} bytes", other.len()),
    }
}

fn handshake(origin: Option<&str>) -> String {
    handshake_at("/ws", origin)
}

fn handshake_at(path: &str, origin: Option<&str>) -> String {
    let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
    format!(
        "GET {path} HTTP/1.1\r\nHost: api.example.com\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{origin}\r\n"
    )
}

#[tokio::test]
async fn default_limits_accept_a_full_frame_and_a_full_message() {
    let (_server, mut socket) = connect(default_router()).await;

    socket
        .send_message(WsMessage::Binary(vec![0; FRAME_LIMIT].into()))
        .await;
    assert_eq!(socket.receive_bytes().await.len(), FRAME_LIMIT);

    send_fragmented(&mut socket, MESSAGE_LIMIT).await;
    assert_eq!(socket.receive_bytes().await.len(), MESSAGE_LIMIT);
}

#[tokio::test]
async fn a_frame_over_64_kib_closes_with_1009() {
    let (_server, mut socket) = connect(default_router()).await;

    socket
        .send_message(WsMessage::Binary(vec![0; FRAME_LIMIT + 1].into()))
        .await;

    assert_closed_as_too_big(&mut socket).await;
}

#[tokio::test]
async fn a_fragmented_message_over_1_mib_closes_with_1009() {
    let (_server, mut socket) = connect(default_router()).await;

    send_fragmented(&mut socket, MESSAGE_LIMIT + 1).await;

    assert_closed_as_too_big(&mut socket).await;
}

#[tokio::test]
async fn sizes_of_the_server_and_of_the_route_replace_the_defaults() {
    let sized = |max_frame_size| WebSocketConfig {
        max_frame_size: Some(max_frame_size),
        ..WebSocketConfig::default()
    };

    for router in [
        router(server_with(sized(16)), echo("/ws")),
        router(ServerConfig::default(), echo("/ws").config(sized(16))),
    ] {
        let (_server, mut socket) = connect(router).await;
        socket.send_message(WsMessage::Binary(vec![0; 16].into())).await;
        assert_eq!(socket.receive_bytes().await.len(), 16);
        socket.send_message(WsMessage::Binary(vec![0; 17].into())).await;
        assert_closed_as_too_big(&mut socket).await;
    }

    let (_server, mut socket) = connect(router(server_with(sized(0)), echo("/ws"))).await;
    socket
        .send_message(WsMessage::Binary(vec![0; FRAME_LIMIT + 1].into()))
        .await;
    assert_eq!(socket.receive_bytes().await.len(), FRAME_LIMIT + 1);
}

#[tokio::test]
async fn a_route_with_its_own_settings_uses_none_of_the_server() {
    let server = server_with(WebSocketConfig {
        max_frame_size: Some(16),
        ..allowing("https://app.example.com")
    });
    let router = router(server, echo("/ws").config(at_most(5)));

    let (_server, mut socket) = connect(router.clone()).await;
    socket.send_message(WsMessage::Binary(vec![0; 17].into())).await;
    assert_eq!(socket.receive_bytes().await.len(), 17);

    let address = serve(problems::checked(router)).await;
    for (origin, status) in [("https://api.example.com", "101"), ("https://app.example.com", "403")] {
        let connection = Connection::open(address, &handshake(Some(origin))).await;
        assert_eq!(connection.status(), status, "{origin}");
    }
}

#[tokio::test]
async fn a_handshake_is_refused_for_a_foreign_origin_only() {
    let address = serve(problems::checked(default_router())).await;

    for origin in [None, Some("https://api.example.com"), Some("http://api.example.com")] {
        let connection = Connection::open(address, &handshake(origin)).await;
        assert_eq!(connection.status(), "101", "{origin:?}: {}", connection.received);
    }

    for origin in ["https://evil.example", "https://api.example.com:8443", "null"] {
        let mut connection = Connection::open(address, &handshake(Some(origin))).await;
        assert_eq!(connection.status(), "403", "{origin}: {}", connection.received);
        connection.read_until("\"code\":\"origin_not_allowed\"").await;
        assert!(
            connection
                .received
                .to_ascii_lowercase()
                .contains("content-type: application/problem+json"),
            "{}",
            connection.received
        );
    }
}

#[tokio::test]
async fn a_handshake_follows_the_configured_origins_and_then_the_cors_policy() {
    const SERVER: &str = "https://server.example.com";
    const ROUTE: &str = "https://route.example.com";
    const CORS: &str = "https://cors.example.com";
    let cases = [
        (
            "the list of the server",
            router(server_with(allowing(SERVER)), echo("/ws").cors(cors_for(CORS))),
            SERVER,
        ),
        (
            "the list of the route",
            router(
                server_with(allowing(SERVER)),
                echo("/ws").config(allowing(ROUTE)).cors(cors_for(CORS)),
            ),
            ROUTE,
        ),
        (
            "the CORS policy without a list",
            router(ServerConfig::default(), echo("/ws").cors(cors_for(CORS))),
            CORS,
        ),
        (
            "the CORS policy when the route replaces the list of the server",
            router(
                server_with(allowing(SERVER)),
                echo("/ws").config(WebSocketConfig::default()).cors(cors_for(CORS)),
            ),
            CORS,
        ),
    ];

    for (rule, router, accepted) in cases {
        let address = serve(problems::checked(router)).await;
        for origin in [SERVER, ROUTE, CORS, "https://api.example.com"] {
            let connection = Connection::open(address, &handshake(Some(origin))).await;
            let expected = if origin == accepted { "101" } else { "403" };
            assert_eq!(connection.status(), expected, "{rule}: {origin}");
        }
        let connection = Connection::open(address, &handshake(None)).await;
        assert_eq!(connection.status(), "101", "{rule}: no origin");
    }
}

#[tokio::test]
async fn each_combination_of_allowed_origins_and_cors_policy_has_its_rule() {
    const OWN: &str = "https://own.example.com";
    const CORS: &str = "https://cors.example.com";
    const SAME: &str = "https://api.example.com";
    const FOREIGN: &str = "https://evil.example";
    let all = [None, Some(SAME), Some(OWN), Some(CORS), Some(FOREIGN)];
    let same_origin: &[Option<&str>] = &[None, Some(SAME)];
    let own_list: &[Option<&str>] = &[None, Some(OWN)];
    let cors_list: &[Option<&str>] = &[None, Some(CORS)];

    for (allowed, cors, accepted) in [
        (None, None, same_origin),
        (None, Some(CORS), cors_list),
        (None, Some("*"), same_origin),
        (Some(OWN), None, own_list),
        (Some(OWN), Some(CORS), own_list),
        (Some(OWN), Some("*"), own_list),
        (Some("*"), None, &all[..]),
        (Some("*"), Some(CORS), &all[..]),
        (Some("*"), Some("*"), &all[..]),
    ] {
        let config = allowed.map_or_else(WebSocketConfig::default, allowing);
        let mut route = echo("/ws");
        if let Some(cors) = cors {
            route = route.cors(cors_for(cors));
        }
        let address = serve(problems::checked(router(server_with(config), route))).await;

        for origin in all {
            let connection = Connection::open(address, &handshake(origin)).await;
            let expected = if accepted.contains(&origin) { "101" } else { "403" };
            assert_eq!(
                connection.status(),
                expected,
                "allowed_origins {allowed:?}, cors {cors:?}, origin {origin:?}"
            );
        }
    }
}

#[test]
fn an_invalid_origin_is_a_configuration_error() {
    const INVALID: &str = "app.example.com";

    for (result, expected) in [
        (
            build(server_with(allowing(INVALID)), echo("/ws")),
            "websocket.allowed_origins[0]",
        ),
        (
            build(ServerConfig::default(), echo("/ws").config(allowing(INVALID))),
            "routes[/ws].websocket.allowed_origins[0]",
        ),
        (
            build(ServerConfig::default(), echo("/ws").cors(cors_for(INVALID))),
            "cors.allowed_origins[0]",
        ),
    ] {
        let error = result.expect_err("an origin needs a scheme");

        assert!(
            matches!(&error, BuildError::Config(ConfigError::InvalidValue { field, .. }) if field == expected),
            "{expected}: {error}"
        );
    }
}

#[test]
fn a_cors_policy_with_any_origin_and_credentials_is_a_configuration_error() {
    let cors = CorsConfig {
        allow_credentials: Some(true),
        ..cors_for("*")
    };

    let error = build(ServerConfig::default(), echo("/ws").cors(cors)).expect_err("the policy is refused");

    assert!(
        matches!(&error, BuildError::Config(ConfigError::ForbiddenCorsPolicy { .. })),
        "{error}"
    );
}

#[tokio::test]
async fn a_connection_over_the_maximum_gets_503_until_one_ends() {
    for router in [
        router(server_with(at_most(1)), echo("/ws")),
        router(ServerConfig::default(), echo("/ws").config(at_most(1))),
    ] {
        let address = serve(problems::checked(router)).await;
        let request = handshake(None);
        let first = Connection::open(address, &request).await;
        assert_eq!(first.status(), "101");

        let mut second = Connection::open(address, &request).await;
        assert_eq!(second.status(), "503");
        second.read_until("\"code\":\"too_many_connections\"").await;
        assert!(second.received.to_ascii_lowercase().contains("\r\nretry-after: 5\r\n"));

        drop(first);

        open_until(address, &request, "101").await;
    }
}

#[tokio::test]
async fn each_route_counts_its_own_connections() {
    let mut builder = RouterBuilder::new(server_with(at_most(1)));
    builder.websocket(echo("/first")).websocket(echo("/second"));
    let address = serve(problems::checked(
        builder.build().expect("a valid application").into_router(),
    ))
    .await;

    let first = Connection::open(address, &handshake_at("/first", None)).await;
    let refused = Connection::open(address, &handshake_at("/first", None)).await;
    let second = Connection::open(address, &handshake_at("/second", None)).await;

    assert_eq!(
        [first.status(), refused.status(), second.status()],
        ["101", "503", "101"]
    );
}

#[tokio::test]
async fn a_refused_handshake_does_not_reach_the_factory() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let route = WebSocketRoute::new("/ws", move |_: WebSocketContext| {
        counter.fetch_add(1, Ordering::SeqCst);
        async { Ok(Echo) }
    });
    let address = serve(problems::checked(router(server_with(at_most(1)), route))).await;

    let foreign = Connection::open(address, &handshake(Some("https://evil.example"))).await;
    assert_eq!(foreign.status(), "403");
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let accepted = Connection::open(address, &handshake(None)).await;
    let one_too_many = Connection::open(address, &handshake(None)).await;
    assert_eq!([accepted.status(), one_too_many.status()], ["101", "503"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_connection_that_the_factory_refuses_gives_its_place_back() {
    let route = WebSocketRoute::new("/ws", |_: WebSocketContext| async {
        Err::<Echo, _>(Error::BadRequest {
            detail: "no such room".to_string(),
        })
    });
    let address = serve(problems::checked(router(server_with(at_most(1)), route))).await;

    for _ in 0..3 {
        let refused = Connection::open(address, &handshake(None)).await;
        assert_eq!(refused.status(), "400", "{}", refused.received);
    }
}
