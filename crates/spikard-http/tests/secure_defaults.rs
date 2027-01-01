//! Runs `fixtures/secure_defaults.json` against a real listener: each control in the table of ADR 0030 has a case, and
//! a server without settings has to pass it.
//!
//! A case is a request with its expected response, which the e2e suites of the bindings run too, or a `probe` for what
//! one request cannot show. `defaults` pins the values behind it, and `config` shortens a time that is too long for a
//! test.

#[path = "common/problems.rs"]
mod problems;

use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use flate2::Compression;
use flate2::write::GzEncoder;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    ApiKeyConfig, ByteStream, Error, Handler, HandlerResult, HttpResponse, JwtConfig, Method, RequestData, Route,
    RouteMetadata, Server, ServerConfig, ServerHandle, SseContext, SseEvent, SseEventProducer, SseRoute,
    StaticFilesConfig, WebSocketContext, WebSocketHandler, WebSocketPayload, WebSocketRoute, WebSocketSender,
};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::io::{ErrorKind, Write};
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroUsize;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tungstenite::Message;
use tungstenite::protocol::frame::Frame;
use tungstenite::protocol::frame::coding::{CloseCode, Data, OpCode};

const FIXTURES: &str = include_str!("../../../fixtures/secure_defaults.json");
const ADR: &str = include_str!("../../../docs/adr/0030-ship-secure-defaults-and-reject-unsafe-configuration.md");

/// Change it together with the fixtures, so that a case cannot get lost.
const CASE_COUNT: usize = 26;

/// The fields of `ServerConfig` whose default a case pins.
const PINNED_FIELDS: &[&str] = &[
    "api_key_auth",
    "asyncapi",
    "development",
    "expose_error_details",
    "header_read_timeout_ms",
    "host",
    "jwt_auth",
    "max_body_size",
    "multipart",
    "openapi",
    "rate_limit",
    "response_headers_timeout_ms",
    "static_files",
    "stream_idle_timeout_ms",
    "trusted_proxies",
];

const ABSENT: &str = "<<absent>>";
const WAIT_LIMIT: Duration = Duration::from_secs(30);
const APP: &str = "/app";
const SSE: &str = "/events";
const WEBSOCKET: &str = "/ws";

#[derive(Deserialize)]
struct Case {
    id: String,
    /// The control in the table of ADR 0030
    row: String,
    #[serde(default)]
    defaults: Map<String, Value>,
    probe: Option<Probe>,
    http: Option<Exchange>,
    behaviour: Option<Behaviour>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Behaviour {
    Fixed { status: u16, body: Value },
    Raise { error: String, message: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    handler: RouteUnderTest,
    request: Request,
    expected_response: Expected,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteUnderTest {
    route: String,
    method: String,
    #[serde(default)]
    middleware: Middleware,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Middleware {
    jwt_auth: Option<JwtConfig>,
    api_key_auth: Option<ApiKeyConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    method: String,
    path: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    status_code: u16,
    body: Value,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Probe {
    LocalAddress {
        expect: IpAddr,
    },
    Http2Preface {},
    BodySize {
        limit: usize,
    },
    CompressedBodySize {
        limit: usize,
    },
    PartialHead {
        config: Value,
        after_ms: u64,
    },
    SlowHandler {
        config: Value,
        after_ms: u64,
        code: String,
    },
    SilentStream {
        config: Value,
        protocol: Protocol,
        after_ms: u64,
    },
    Multipart {
        config: Value,
        part: PartKind,
        accepted: Parts,
        refused: Parts,
        code: String,
    },
    /// Each number is the size of one frame of the message
    WebsocketSize {
        accepted: Vec<usize>,
        refused: Vec<usize>,
    },
    WebsocketOrigin {
        foreign: String,
    },
    Requests {
        #[serde(default)]
        config: Value,
        #[serde(default = "once")]
        repeat: usize,
        requests: Vec<StatusOf>,
    },
    StaticFiles {
        files: BTreeMap<String, String>,
        /// A symlink to a file outside the directory
        link_outside: String,
        requests: Vec<StatusOf>,
    },
    SecretRedaction {
        config: Value,
        secrets: Vec<String>,
    },
}

const fn once() -> usize {
    1
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Protocol {
    Sse,
    Websocket,
    Response,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PartKind {
    Field,
    File,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parts {
    count: usize,
    bytes: usize,
}

/// A `GET` request and the status that it has to get.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatusOf {
    path: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    status: u16,
}

fn cases() -> Vec<Case> {
    serde_json::from_str(FIXTURES).expect("every case has the known shape")
}

/// The settings of a server on a free port. A later entry of `overrides` wins; without any, all defaults apply.
fn config(overrides: &[&Value]) -> ServerConfig {
    let known = default_fields();
    let mut settings = Map::new();
    for (field, value) in overrides.iter().filter_map(|value| value.as_object()).flatten() {
        assert!(known.contains_key(field), "`{field}` is not a setting of the server");
        settings.insert(field.clone(), value.clone());
    }
    ServerConfig {
        port: 0,
        ..serde_json::from_value(Value::Object(settings)).expect("a valid configuration")
    }
}

fn default_fields() -> Map<String, Value> {
    match serde_json::to_value(ServerConfig::default()) {
        Ok(Value::Object(fields)) => fields,
        other => panic!("the configuration is not an object: {other:?}"),
    }
}

enum App {
    Answer(Value),
    Fail(String),
    Never,
    SilentStream,
}

impl Handler for App {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            match self {
                Self::Answer(body) => Ok(HttpResponse::json(body.clone())),
                Self::Fail(message) => Err(Error::internal(message.clone())),
                Self::Never => std::future::pending().await,
                Self::SilentStream => {
                    let (sender, stream) = ByteStream::channel(NonZeroUsize::MIN);
                    // ~keep The stream would end if the sender were dropped here.
                    tokio::spawn(async move { sender.closed().await });
                    Ok(HttpResponse::stream(stream))
                }
            }
        })
    }
}

struct SilentEvents;

impl SseEventProducer for SilentEvents {
    async fn next_event(&mut self) -> Option<SseEvent> {
        std::future::pending().await
    }
}

struct EchoMessages;

impl WebSocketHandler for EchoMessages {
    async fn on_message(&mut self, socket: &WebSocketSender, message: WebSocketPayload) -> Result<(), Error> {
        socket.send(message).await.map_err(Error::internal)
    }
}

/// Start a server with the given route, an SSE route and a WebSocket route.
async fn serve(config: ServerConfig, route: Route, app: App) -> ServerHandle {
    let metadata = RouteMetadata {
        method: route.method.to_string(),
        path: route.path.clone(),
        handler_name: route.handler_name.clone(),
        ..RouteMetadata::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(route, metadata, Arc::new(app))
        .expect("a valid route")
        .sse(SseRoute::new(SSE, |_: SseContext| async { Ok(SilentEvents) }))
        .websocket(WebSocketRoute::new(WEBSOCKET, |_: WebSocketContext| async {
            Ok(EchoMessages)
        }));
    Server::start(builder.build().expect("a valid application"))
        .await
        .expect("the server starts")
}

fn route(method: Method) -> Route {
    Route {
        method,
        path: APP.to_string(),
        handler_name: "app".to_string(),
        ..Route::default()
    }
}

fn reached() -> App {
    App::Answer(json!({"handler": "reached"}))
}

struct Response {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl Response {
    fn parse(received: &[u8]) -> Option<Self> {
        let received = String::from_utf8_lossy(received);
        let (head, body) = received.split_once("\r\n\r\n")?;
        let mut lines = head.split("\r\n");
        let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_string()))
            .collect();
        Some(Self {
            status,
            headers,
            body: body.to_string(),
        })
    }

    /// Whether the body is as long as announced. One without a length ends with the connection.
    fn is_complete(&self) -> bool {
        self.headers
            .get("content-length")
            .and_then(|length| length.parse().ok())
            .is_some_and(|length: usize| self.body.len() >= length)
    }

    /// Assert that an error response keeps the contract of `common/problems.rs`.
    fn assert_problem(&self) {
        let status = StatusCode::from_u16(self.status).expect("a status");
        let mut headers = HeaderMap::new();
        if let Some(content_type) = self.headers.get("content-type") {
            headers.insert(CONTENT_TYPE, content_type.parse().expect("a header value"));
        }
        if let Err(reason) = problems::parse_problem(status, &headers, self.body.as_bytes()) {
            panic!("{reason}");
        }
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|error| panic!("{error}: {}", self.body))
    }
}

/// Read until `is_enough`, or until the server closes the connection.
async fn read(stream: &mut TcpStream, is_enough: impl Fn(&[u8]) -> bool + Send + Sync) -> Vec<u8> {
    let mut received = Vec::new();
    let reading = async {
        while !is_enough(&received) {
            match stream.read_buf(&mut received).await {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) if is_closed(error.kind()) => break,
                Err(error) => panic!("cannot read the response: {error}"),
            }
        }
    };
    tokio::time::timeout(WAIT_LIMIT, reading)
        .await
        .expect("the server answers or closes the connection in time");
    received
}

const fn is_closed(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe
    )
}

async fn connect(address: SocketAddr, request: &[u8]) -> TcpStream {
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream.write_all(request).await.expect("send the request");
    stream
}

async fn send(address: SocketAddr, request: &[u8]) -> Response {
    let mut stream = connect(address, request).await;
    let received = read(&mut stream, |received| {
        Response::parse(received).is_some_and(|response| response.is_complete())
    })
    .await;
    let response =
        Response::parse(&received).unwrap_or_else(|| panic!("no response: {}", String::from_utf8_lossy(&received)));
    if response.status >= 400 {
        response.assert_problem();
    }
    response
}

fn head(address: SocketAddr, request_line: &str, headers: &[(&str, &str)]) -> Vec<u8> {
    let mut head = format!("{request_line} HTTP/1.1\r\nHost: {address}\r\n");
    for &(name, value) in headers {
        head.extend([name, ": ", value, "\r\n"]);
    }
    head.push_str("\r\n");
    head.into_bytes()
}

async fn get(address: SocketAddr, path: &str, headers: &BTreeMap<String, String>) -> Response {
    let mut headers: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    headers.push(("Connection", "close"));
    send(address, &head(address, &format!("GET {path}"), &headers)).await
}

/// Send a body with its length.
async fn post(address: SocketAddr, headers: &[(&str, &str)], body: &[u8]) -> Response {
    let length = body.len().to_string();
    let mut all = vec![("Connection", "close"), ("Content-Length", length.as_str())];
    all.extend_from_slice(headers);
    let mut request = head(address, &format!("POST {APP}"), &all);
    request.extend_from_slice(body);
    send(address, &request).await
}

/// Check one case. `flipped` holds settings that replace the defaults, to show that the case notices them.
async fn run(case: Case, flipped: Value) {
    match (case.probe, case.http, case.behaviour) {
        (Some(probe), None, None) => run_probe(probe, &flipped).await,
        (None, Some(exchange), Some(behaviour)) => run_exchange(exchange, behaviour, &flipped).await,
        _ => panic!("a case has a `probe`, or `http` with a `behaviour`"),
    }
}

async fn run_exchange(exchange: Exchange, behaviour: Behaviour, flipped: &Value) {
    let Exchange {
        handler,
        request,
        expected_response: expected,
    } = exchange;
    assert_eq!((handler.method.as_str(), request.method.as_str()), ("GET", "GET"));
    let route = Route {
        path: handler.route,
        jwt_auth: handler.middleware.jwt_auth,
        api_key_auth: handler.middleware.api_key_auth,
        ..route(Method::Get)
    };
    let app = match behaviour {
        Behaviour::Fixed { status, body } => {
            assert_eq!(status, 200, "a handler here answers 200");
            App::Answer(body)
        }
        Behaviour::Raise { error, message } => App::Fail(format!("{error}: {message}")),
    };
    let server = serve(config(&[flipped]), route, app).await;

    let response = get(server.local_addr(), &request.path, &request.headers).await;

    assert_eq!(response.status, expected.status_code, "{}", response.body);
    assert_eq!(response.json(), expected.body);
    for (name, value) in expected.headers {
        let value = Some(value.as_str()).filter(|value| *value != ABSENT);
        assert_eq!(response.headers.get(&name).map(String::as_str), value, "{name}");
    }
}

async fn run_probe(probe: Probe, flipped: &Value) {
    match probe {
        Probe::LocalAddress { expect } => {
            let server = serve(config(&[flipped]), route(Method::Get), reached()).await;
            assert_eq!(server.local_addr().ip(), expect);
        }
        Probe::Http2Preface {} => http2_preface(config(&[flipped])).await,
        Probe::BodySize { limit } => body_size(config(&[flipped]), limit).await,
        Probe::CompressedBodySize { limit } => compressed_body_size(config(&[flipped]), limit).await,
        Probe::PartialHead { config: own, after_ms } => {
            partial_head(config(&[&own, flipped]), Duration::from_millis(after_ms)).await;
        }
        Probe::SlowHandler {
            config: own,
            after_ms,
            code,
        } => slow_handler(config(&[&own, flipped]), Duration::from_millis(after_ms), &code).await,
        Probe::SilentStream {
            config: own,
            protocol,
            after_ms,
        } => silent_stream(config(&[&own, flipped]), protocol, Duration::from_millis(after_ms)).await,
        Probe::Multipart {
            config: own,
            part,
            accepted,
            refused,
            code,
        } => multipart(config(&[&own, flipped]), part, (accepted, refused), &code).await,
        Probe::WebsocketSize { accepted, refused } => websocket_size(config(&[flipped]), accepted, refused).await,
        Probe::WebsocketOrigin { foreign } => websocket_origin(config(&[flipped]), &foreign).await,
        Probe::Requests {
            config: own,
            repeat,
            requests,
        } => {
            let server = serve(config(&[&own, flipped]), route(Method::Get), reached()).await;
            for _ in 0..repeat {
                assert_statuses(server.local_addr(), &requests).await;
            }
        }
        Probe::StaticFiles {
            files,
            link_outside,
            requests,
        } => static_files(config(&[flipped]), &files, &link_outside, &requests).await,
        Probe::SecretRedaction { config: own, secrets } => secret_redaction(&config(&[&own, flipped]), &secrets),
    }
}

async fn assert_statuses(address: SocketAddr, requests: &[StatusOf]) {
    assert!(!requests.is_empty(), "a probe without a request checks nothing");
    for request in requests {
        let response = get(address, &request.path, &request.headers).await;
        assert_eq!(response.status, request.status, "{}: {}", request.path, response.body);
    }
}

async fn http2_preface(config: ServerConfig) {
    const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
    const EMPTY_SETTINGS_FRAME: &[u8] = &[0, 0, 0, 4, 0, 0, 0, 0, 0];
    let server = serve(config, route(Method::Get), reached()).await;

    let mut stream = connect(server.local_addr(), &[PREFACE, EMPTY_SETTINGS_FRAME].concat()).await;
    let received = read(&mut stream, |_| false).await;

    // ~keep An HTTP/2 server answers with a SETTINGS frame, which starts with its length.
    assert!(
        received.is_empty() || received.starts_with(b"HTTP/1.1 4"),
        "{received:?}"
    );
}

async fn body_size(config: ServerConfig, limit: usize) {
    const BINARY: (&str, &str) = ("Content-Type", "application/octet-stream");
    let server = serve(config, route(Method::Post), reached()).await;
    let address = server.local_addr();
    let refused = limit + 1;

    let accepted = post(address, &[BINARY], &vec![0; limit]).await;
    assert_eq!(accepted.status, 200, "{}", accepted.body);

    // ~keep Only the head, and below no last chunk: bytes that the server leaves unread can reset the connection.
    let length = refused.to_string();
    let declared = [BINARY, ("Connection", "close"), ("Content-Length", length.as_str())];
    let declared = send(address, &head(address, &format!("POST {APP}"), &declared)).await;
    assert_eq!(declared.status, 413, "declared length: {}", declared.body);

    let chunked = [BINARY, ("Connection", "close"), ("Transfer-Encoding", "chunked")];
    let mut request = head(address, &format!("POST {APP}"), &chunked);
    request.extend_from_slice(format!("{refused:x}\r\n").as_bytes());
    request.resize(request.len() + refused, 0);
    let streamed = send(address, &request).await;
    assert_eq!(streamed.status, 413, "without a length: {}", streamed.body);
}

async fn compressed_body_size(config: ServerConfig, limit: usize) {
    let server = serve(config, route(Method::Post), reached()).await;

    for (size, status) in [(limit, 200), (limit + 1, 413)] {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&vec![0; size]).expect("compress");
        let body = encoder.finish().expect("compress");
        let headers = [
            ("Content-Type", "application/octet-stream"),
            ("Content-Encoding", "gzip"),
        ];

        let response = post(server.local_addr(), &headers, &body).await;

        assert_eq!(response.status, status, "{size} bytes: {}", response.body);
    }
}

async fn partial_head(config: ServerConfig, after: Duration) {
    let server = serve(config, route(Method::Get), reached()).await;
    let start = Instant::now();

    let mut stream = connect(server.local_addr(), b"GET /app HTTP/1.1\r\nHost:").await;
    let received = read(&mut stream, |_| false).await;

    assert!(!received.starts_with(b"HTTP/1.1 2"), "{received:?}");
    assert!(start.elapsed() >= after, "closed after {:?}", start.elapsed());
}

async fn slow_handler(config: ServerConfig, after: Duration, code: &str) {
    let server = serve(config, route(Method::Get), App::Never).await;
    let start = Instant::now();

    let response = get(server.local_addr(), APP, &BTreeMap::new()).await;

    assert_eq!(response.status, 408, "{}", response.body);
    assert_eq!(response.json()["code"], code);
    assert!(start.elapsed() >= after, "answered after {:?}", start.elapsed());
}

async fn silent_stream(config: ServerConfig, protocol: Protocol, after: Duration) {
    let server = serve(config, route(Method::Get), App::SilentStream).await;
    let address = server.local_addr();
    let start = Instant::now();

    let path = match protocol {
        Protocol::Sse => SSE,
        Protocol::Response => APP,
        Protocol::Websocket => {
            blocking(move || {
                wait_for_close(&mut open_websocket(address));
            })
            .await;
            assert!(start.elapsed() >= after, "closed after {:?}", start.elapsed());
            return;
        }
    };
    let request = head(address, &format!("GET {path}"), &[("Connection", "close")]);
    let mut stream = connect(address, &request).await;
    let received = read(&mut stream, |_| false).await;

    let response = Response::parse(&received).expect("the head of the response");
    assert_eq!(response.status, 200, "{}", response.body);
    assert!(start.elapsed() >= after, "closed after {:?}", start.elapsed());
}

async fn multipart(config: ServerConfig, kind: PartKind, (accepted, refused): (Parts, Parts), code: &str) {
    const BOUNDARY: &str = "spikard-boundary";
    let server = serve(config, route(Method::Post), reached()).await;
    let content_type = format!("multipart/form-data; boundary={BOUNDARY}");
    let body = |parts: Parts| {
        let content = "x".repeat(parts.bytes);
        let mut body = String::new();
        for index in 0..parts.count {
            let name = format!("name=\"part_{index}\"");
            let detail = match kind {
                PartKind::Field => "",
                PartKind::File => "; filename=\"a.txt\"\r\nContent-Type: text/plain",
            };
            body.extend([
                "--",
                BOUNDARY,
                "\r\nContent-Disposition: form-data; ",
                name.as_str(),
                detail,
            ]);
            body.extend(["\r\n\r\n", content.as_str(), "\r\n"]);
        }
        body.extend(["--", BOUNDARY, "--\r\n"]);
        body
    };
    let headers = [("Content-Type", content_type.as_str())];

    let response = post(server.local_addr(), &headers, body(accepted).as_bytes()).await;
    assert_eq!(response.status, 200, "{}", response.body);

    let response = post(server.local_addr(), &headers, body(refused).as_bytes()).await;
    assert_eq!(response.status, 413, "{}", response.body);
    assert_eq!(response.json()["code"], code);
}

type Socket = tungstenite::WebSocket<std::net::TcpStream>;

/// Run the blocking WebSocket client beside the server.
async fn blocking(client: impl FnOnce() + Send + 'static) {
    tokio::task::spawn_blocking(client).await.expect("the client finishes");
}

fn open_websocket(address: SocketAddr) -> Socket {
    let stream = std::net::TcpStream::connect(address).expect("connect");
    stream.set_read_timeout(Some(WAIT_LIMIT)).expect("a read timeout");
    let (socket, _response) =
        tungstenite::client(format!("ws://{address}{WEBSOCKET}"), stream).expect("the server accepts the handshake");
    socket
}

/// Send one binary message as frames of the given sizes.
fn send_frames(socket: &mut Socket, sizes: &[usize]) {
    for (index, size) in sizes.iter().enumerate() {
        let kind = if index == 0 { Data::Binary } else { Data::Continue };
        let frame = Frame::message(vec![0; *size], OpCode::Data(kind), index + 1 == sizes.len());
        socket.send(Message::Frame(frame)).expect("send a frame");
    }
}

/// The code of the close frame, or `None` when the connection ended without one.
fn wait_for_close(socket: &mut Socket) -> Option<CloseCode> {
    loop {
        match socket.read() {
            Ok(Message::Close(frame)) => return frame.map(|frame| frame.code),
            Ok(Message::Ping(_) | Message::Pong(_)) => {}
            Ok(message) => panic!("a message of {} bytes instead of the end", message.len()),
            Err(tungstenite::Error::Io(error)) if !is_closed(error.kind()) => panic!("still open: {error}"),
            Err(_) => return None,
        }
    }
}

async fn websocket_size(config: ServerConfig, accepted: Vec<usize>, refused: Vec<usize>) {
    let server = serve(config, route(Method::Get), reached()).await;
    let address = server.local_addr();

    blocking(move || {
        let mut socket = open_websocket(address);
        send_frames(&mut socket, &accepted);
        let echoed = socket.read().expect("the echo of the message");
        assert_eq!(echoed.len(), accepted.iter().sum::<usize>());

        send_frames(&mut socket, &refused);
        assert_eq!(wait_for_close(&mut socket), Some(CloseCode::Size));
    })
    .await;
}

async fn websocket_origin(config: ServerConfig, foreign: &str) {
    let server = serve(config, route(Method::Get), reached()).await;
    let address = server.local_addr();
    let own = format!("http://{address}");

    for (origin, status) in [(None, 101), (Some(own.as_str()), 101), (Some(foreign), 403)] {
        let mut headers = vec![
            ("Connection", "Upgrade"),
            ("Upgrade", "websocket"),
            ("Sec-WebSocket-Version", "13"),
            ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ];
        headers.extend(origin.map(|origin| ("Origin", origin)));

        let mut stream = connect(address, &head(address, &format!("GET {WEBSOCKET}"), &headers)).await;
        let received = read(&mut stream, |received| Response::parse(received).is_some()).await;

        let response = Response::parse(&received).expect("an answer to the handshake");
        assert_eq!(response.status, status, "{origin:?}");
    }
}

async fn static_files(
    config: ServerConfig,
    files: &BTreeMap<String, String>,
    link_outside: &str,
    requests: &[StatusOf],
) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path().join("public");
    for (name, content) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().expect("a parent directory")).expect("create a directory");
        std::fs::write(path, content).expect("write a file");
    }
    let outside = directory.path().join("outside.txt");
    std::fs::write(&outside, "outside").expect("write a file");
    link(&outside, &root.join(link_outside));

    let config = ServerConfig {
        static_files: vec![StaticFilesConfig {
            directory: root.display().to_string(),
            route_prefix: "/static".to_string(),
            ..StaticFilesConfig::default()
        }],
        ..config
    };
    let server = serve(config, route(Method::Get), reached()).await;

    assert_statuses(server.local_addr(), requests).await;
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).expect("create a symlink");
}

/// Other systems need a permission to create a symlink, so the file is missing there.
#[cfg(not(unix))]
fn link(_target: &Path, _link: &Path) {}

fn secret_redaction(config: &ServerConfig, secrets: &[String]) {
    assert!(config.jwt_auth.is_some() && config.api_key_auth.is_some());
    let debug = format!("{config:?}");
    let serialized = serde_json::to_string(config).expect("the configuration serializes");

    for secret in secrets {
        assert!(!debug.contains(secret), "Debug output has a secret");
        assert!(
            !serialized.contains(secret),
            "the serialized configuration has a secret"
        );
    }
}

/// The controls in the table of defaults of ADR 0030.
fn adr_rows() -> BTreeSet<&'static str> {
    ADR.lines()
        .skip_while(|line| !line.starts_with("| Control "))
        .skip(2)
        .map_while(|line| line.strip_prefix("| "))
        .filter_map(|line| line.split(" |").next())
        .collect()
}

/// The fields of `defaults` that `actual` gives another value.
fn changed_defaults(case: &Case, actual: &Map<String, Value>) -> Vec<String> {
    case.defaults
        .iter()
        .filter(|(field, value)| actual.get(*field) != Some(*value))
        .map(|(field, _)| field.clone())
        .collect()
}

#[tokio::test]
async fn a_server_without_settings_passes_every_case() {
    let cases = cases();
    assert_eq!(
        cases.len(),
        CASE_COUNT,
        "change `CASE_COUNT` together with the fixtures"
    );

    let mut failed = Vec::new();
    for case in cases {
        let id = case.id.clone();
        // ~keep A task of its own, so that one failure does not hide the next.
        if tokio::spawn(run(case, Value::Null)).await.is_err() {
            failed.push(id);
        }
    }
    assert!(failed.is_empty(), "failed cases: {failed:#?}");
}

#[test]
fn every_control_of_the_adr_has_a_case() {
    let cases = cases();
    let covered: BTreeSet<&str> = cases.iter().map(|case| case.row.as_str()).collect();
    let rows = adr_rows();

    assert_eq!(rows.len(), 17, "{rows:?}");
    assert_eq!(covered, rows);
}

#[test]
fn the_defaults_have_the_pinned_values() {
    let actual = default_fields();
    let cases = cases();

    for case in &cases {
        let changed = changed_defaults(case, &actual);
        assert!(changed.is_empty(), "{}: {changed:?}", case.id);
    }
    let pinned: BTreeSet<&str> = cases
        .iter()
        .flat_map(|case| case.defaults.keys())
        .map(String::as_str)
        .collect();
    let expected: BTreeSet<&str> = PINNED_FIELDS.iter().copied().collect();
    assert_eq!(pinned, expected);
}

#[test]
fn a_changed_default_is_found() {
    for case in cases() {
        for field in case.defaults.keys() {
            let mut actual = default_fields();
            actual.insert(field.clone(), json!("changed"));

            assert_eq!(changed_defaults(&case, &actual), [field.as_str()], "{}", case.id);
        }
    }
}

#[tokio::test]
async fn a_server_with_a_flipped_default_fails_its_case() {
    let flips = [
        ("secure_defaults_bind_address", json!({"host": "0.0.0.0"})),
        (
            "secure_defaults_body_size",
            json!({"max_body_size": 0, "response_headers_timeout_ms": 2_000}),
        ),
        (
            "secure_defaults_decompressed_body_size",
            json!({"max_body_size": 0, "response_headers_timeout_ms": 2_000}),
        ),
        (
            "secure_defaults_multipart_parts",
            json!({"multipart": {"max_parts": 0}}),
        ),
        (
            "secure_defaults_response_headers_timeout",
            json!({"response_headers_timeout_ms": 1}),
        ),
        (
            "secure_defaults_rate_limiter_is_off",
            json!({"rate_limit": {"requests": 1, "period_ms": 600_000}}),
        ),
        (
            "secure_defaults_rate_limit_key",
            json!({"trusted_proxies": ["127.0.0.1"]}),
        ),
        (
            "secure_defaults_error_detail_is_hidden",
            json!({"expose_error_details": true}),
        ),
        (
            "secure_defaults_documentation_is_off",
            json!({"openapi": serde_json::to_value(spikard_http::OpenApiConfig {
                enabled: true,
                ..spikard_http::OpenApiConfig::default()
            }).expect("the configuration serializes")}),
        ),
    ];

    for (id, flipped) in flips {
        let case = cases()
            .into_iter()
            .find(|case| case.id == id)
            .unwrap_or_else(|| panic!("no case `{id}`"));

        // ~keep A flip that is not valid would fail the case for the wrong reason.
        config(&[&flipped]).validate().expect("a valid configuration");

        let failure = tokio::spawn(run(case, flipped)).await.expect_err(id);

        assert!(failure.is_panic(), "{id}");
    }
}
