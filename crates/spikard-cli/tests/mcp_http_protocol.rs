//! Over-the-wire test of the HTTP transport: who is let in, and that the token stays out of the logs.
//!
//! The requests are written by hand, because the tests need control over the `Host`, `Origin` and
//! `Authorization` headers.
#![cfg(feature = "mcp-http")]

#[path = "support/cases.rs"]
mod cases;

use cases::{document, reset, run_cli};
use serde_json::{Value, json};
use spikard_http::mcp::PROTOCOL_REVISION;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tempfile::{TempDir, tempdir};

const TIMEOUT: Duration = Duration::from_secs(60);
const TOKEN_VARIABLE: &str = "SPIKARD_MCP_TOKEN";
const TOKEN: &str = "integration-test-token-0123456789abcdef";

fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().join("work");
    reset(&work);
    (directory, work)
}

/// A `spikard mcp --transport http` process on a free port.
struct HttpServer {
    child: Child,
    address: String,
    stderr: Receiver<String>,
    log: Vec<String>,
}

impl HttpServer {
    fn start(work: &Path, token: Option<&str>) -> Self {
        Self::start_on("127.0.0.1", work, token)
    }

    fn start_on(host: &str, work: &Path, token: Option<&str>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_spikard"));
        command
            .args(["mcp", "--transport", "http", "--host", host, "--port", "0", "--root"])
            .arg(work)
            .env("RUST_LOG", "trace")
            .env_remove(TOKEN_VARIABLE)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(token) = token {
            command.env(TOKEN_VARIABLE, token);
        }
        let mut child = command.spawn().expect("spikard mcp should start");
        let stderr = child.stderr.take().expect("stderr is piped");
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                if sender.send(line.expect("stderr is UTF-8")).is_err() {
                    break;
                }
            }
        });
        let mut server = Self {
            child,
            address: String::new(),
            stderr: receiver,
            log: Vec::new(),
        };
        server.address = server.read_address();
        server
    }

    /// Read the log up to the line that names the endpoint.
    fn read_address(&mut self) -> String {
        loop {
            let line = self
                .stderr
                .recv_timeout(TIMEOUT)
                .unwrap_or_else(|error| panic!("the server is not listening: {error}\n{}", self.log.join("\n")));
            let address = line
                .split_once("url=http://")
                .and_then(|(_, url)| url.split_once("/mcp"))
                .map(|(address, _)| address.to_string());
            self.log.push(line);
            if let Some(address) = address {
                return address;
            }
        }
    }

    fn send(&self, request: &Request) -> Response {
        let body = request.body.to_string();
        let mut stream = TcpStream::connect(&self.address).expect("connect");
        stream.set_read_timeout(Some(TIMEOUT)).expect("set timeout");
        let mut head = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
            request.path,
            self.address,
            body.len()
        );
        for (name, value) in &request.headers {
            write!(head, "{name}: {value}\r\n").expect("write to a string");
        }
        stream
            .write_all(format!("{head}\r\n{body}").as_bytes())
            .expect("send request");
        Response::read(BufReader::new(stream), request.body.get("id"))
    }

    /// Stop the server and return everything it wrote to stdout and stderr.
    fn stop(mut self) -> (String, String) {
        self.child.kill().expect("stop the server");
        self.child.wait().expect("the server stopped");
        let mut stdout = String::new();
        let mut pipe = self.child.stdout.take().expect("stdout is piped");
        pipe.read_to_string(&mut stdout).expect("stdout is UTF-8");
        while let Ok(line) = self.stderr.recv_timeout(TIMEOUT) {
            self.log.push(line);
        }
        (stdout, self.log.join("\n"))
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        // ~keep Reached with a running process only when an assertion failed.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Request {
    path: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Value,
}

/// The `_meta` of a request that names `revision`.
fn request_meta(revision: &str) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": revision,
        "io.modelcontextprotocol/clientInfo": { "name": "http-test", "version": "0.0.0" },
        "io.modelcontextprotocol/clientCapabilities": {}
    })
}

impl Request {
    const fn new(body: Value) -> Self {
        Self {
            path: "/mcp",
            headers: Vec::new(),
            body,
        }
    }

    /// A request as `revision` has it: the headers repeat what the body says.
    fn rpc(revision: &str, id: u32, method: &str, mut params: Value) -> Self {
        params["_meta"] = request_meta(revision);
        let name = params["name"].as_str().map(str::to_string);
        let request = Self::new(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .header("MCP-Protocol-Version", revision)
            .header("Mcp-Method", method);
        match name {
            Some(name) => request.header("Mcp-Name", &name),
            None => request,
        }
    }

    fn discover() -> Self {
        Self::rpc(PROTOCOL_REVISION, 1, "server/discover", json!({}))
    }

    /// The handshake of the earlier revisions.
    fn initialize() -> Self {
        Self::new(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "http-test", "version": "0.0.0" }
            }
        }))
    }

    fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.to_string()));
        self
    }

    fn token(self, token: &str) -> Self {
        self.header("Authorization", &format!("Bearer {token}"))
    }
}

struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    /// The body, or the JSON-RPC message with the ID of the request
    body: String,
}

impl Response {
    fn read(mut reader: BufReader<TcpStream>, id: Option<&Value>) -> Self {
        let status = read_line(&mut reader);
        let status = status.split(' ').nth(1).and_then(|status| status.parse().ok());
        let mut headers = Vec::new();
        loop {
            let line = read_line(&mut reader);
            let Some((name, value)) = line.split_once(':') else {
                break;
            };
            headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
        }
        let mut response = Self {
            status: status.expect("a status line"),
            headers,
            body: String::new(),
        };
        if response.header("transfer-encoding") == Some("chunked") {
            response.body = read_chunks(&mut reader, id);
        } else {
            reader.read_to_string(&mut response.body).expect("read body");
        }
        response
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|error| panic!("{error}: {:?}", self.body))
    }

    /// Result of a JSON-RPC request.
    fn result(&self) -> Value {
        assert_eq!(self.status, 200, "{}", self.body);
        let message = self.json();
        assert!(message.get("error").is_none(), "{message}");
        message["result"].clone()
    }
}

fn read_line(reader: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    reader.read_line(&mut line).expect("read line");
    line.trim_end().to_string()
}

/// Read a chunked body. In an event stream, stop at the message that answers the request `id`.
fn read_chunks(reader: &mut BufReader<TcpStream>, id: Option<&Value>) -> String {
    let mut body = Vec::new();
    loop {
        let size = read_line(reader);
        let size = usize::from_str_radix(&size, 16).unwrap_or_else(|error| panic!("chunk size {size:?}: {error}"));
        if size == 0 {
            return String::from_utf8(body).expect("the body is UTF-8");
        }
        let start = body.len();
        body.resize(start + size, 0);
        reader.read_exact(&mut body[start..]).expect("read chunk");
        assert_eq!(read_line(reader), "", "a chunk ends with a line break");

        let answer = String::from_utf8_lossy(&body)
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .find(|message| id.is_some() && message.get("id") == id);
        if let Some(answer) = answer {
            return answer.to_string();
        }
    }
}

#[test]
fn a_client_with_the_token_can_use_the_tools() {
    let (_directory, work) = project();
    let server = HttpServer::start(&work, Some(TOKEN));

    let response = server.send(&Request::discover().token(TOKEN));
    let discovered = response.result();
    assert_eq!(
        discovered["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "spikard-mcp"
    );
    assert_eq!(discovered["supportedVersions"], json!([PROTOCOL_REVISION]));
    assert_eq!(response.header("mcp-session-id"), None);
    let send = |id: u32, method: &str, params: Value| {
        server.send(&Request::rpc(PROTOCOL_REVISION, id, method, params).token(TOKEN))
    };

    let listed = send(2, "tools/list", json!({})).result();
    let count = listed["tools"].as_array().map(Vec::len);
    assert_eq!(count, Some(spikard_cli::operations::OPERATIONS.len()));

    let called = send(
        3,
        "tools/call",
        json!({
            "name": "generate_openapi",
            "arguments": { "schema": "openapi.yaml", "language": "python", "out": "code" }
        }),
    )
    .result();
    assert_eq!(called["structuredContent"]["files"][0]["action"], "create", "{called}");
    assert!(work.join("code/handlers.py").is_file());

    let (stdout, log) = server.stop();
    assert_eq!(stdout, "");
    // Without the messages of the library in the log, the absence of the token would prove nothing.
    assert!(log.contains("tools/call"), "the trace log is incomplete: {log}");
    assert!(!log.contains(TOKEN), "the token is in the log");
}

#[test]
fn only_the_pinned_revision_is_served() {
    let (_directory, work) = project();
    let server = HttpServer::start(&work, Some(TOKEN));
    let refused = |response: &Response, requested: &str| {
        let error = &response.json()["error"];
        assert_eq!(error["code"], -32022, "{}", response.body);
        assert_eq!(error["data"]["requested"], requested, "{}", response.body);
        assert_eq!(
            error["data"]["supported"],
            json!([PROTOCOL_REVISION]),
            "{}",
            response.body
        );
        assert_eq!(response.header("mcp-session-id"), None);
    };

    refused(&server.send(&Request::initialize().token(TOKEN)), "2025-06-18");
    for revision in ["2025-06-18", "2025-11-25", "2099-01-01"] {
        let response = server.send(&Request::rpc(revision, 1, "tools/list", json!({})).token(TOKEN));
        assert_eq!(response.status, 400, "{revision}: {}", response.body);
        refused(&response, revision);
    }

    // A request that names no revision would otherwise count as one of an earlier revision.
    let bare = Request::new(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).token(TOKEN);
    let response = server.send(&bare);
    assert_eq!(response.status, 400, "{}", response.body);
    assert_eq!(response.json()["error"]["code"], -32020, "{}", response.body);
    server.stop();
}

#[test]
fn a_request_without_the_token_is_unauthorized() {
    let (_directory, work) = project();
    let server = HttpServer::start(&work, Some(TOKEN));

    let wrong = format!("{}x", &TOKEN[..TOKEN.len() - 1]);
    let requests = [
        Request::discover(),
        Request::discover().token(&wrong),
        Request::discover().header("Authorization", &format!("Basic {TOKEN}")),
        Request::discover().header("Mcp-Session-Id", "guessed"),
        Request {
            path: "/",
            ..Request::discover()
        },
    ];
    for request in requests {
        let response = server.send(&request);
        let context = format!("{} {:?}", request.path, request.headers);
        assert_eq!(response.status, 401, "{context}");
        assert_eq!(response.header("www-authenticate"), Some("Bearer"), "{context}");
        assert_eq!(
            response.header("content-type"),
            Some("application/problem+json"),
            "{context}"
        );
        assert_eq!(response.json()["status"], 401, "{context}");
        assert_eq!(response.json()["code"], "unauthorized", "{context}");
    }

    let accepted = server.send(&Request::discover().token(TOKEN));
    assert_eq!(accepted.status, 200, "{}", accepted.body);
    server.stop();
}

#[test]
fn a_foreign_origin_is_rejected() {
    let (_directory, work) = project();
    let server = HttpServer::start(&work, Some(TOKEN));
    let own = format!("http://{}", server.address);

    for (origin, status) in [
        ("https://evil.example", 403),
        ("http://localhost:1", 403),
        ("null", 403),
        (own.as_str(), 200),
    ] {
        let response = server.send(&Request::discover().token(TOKEN).header("Origin", origin));
        assert_eq!(response.status, status, "{origin}: {}", response.body);
    }
    server.stop();
}

/// Only Linux answers on every address in 127.0.0.0/8 without further set-up.
#[cfg(target_os = "linux")]
#[test]
fn a_server_on_another_loopback_address_accepts_its_own_name() {
    let (_directory, work) = project();
    let server = HttpServer::start_on("127.0.0.2", &work, Some(TOKEN));
    assert!(server.address.starts_with("127.0.0.2:"), "{}", server.address);
    let own = format!("http://{}", server.address);

    let accepted = server.send(&Request::discover().token(TOKEN).header("Origin", &own));
    assert_eq!(accepted.status, 200, "{}", accepted.body);
    let foreign = server.send(
        &Request::discover()
            .token(TOKEN)
            .header("Origin", "https://evil.example"),
    );
    assert_eq!(foreign.status, 403, "{}", foreign.body);
    server.stop();
}

#[test]
fn a_generated_token_is_shown_once_on_stderr() {
    let (_directory, work) = project();
    let server = HttpServer::start(&work, None);
    let token = server
        .log
        .iter()
        .find_map(|line| line.strip_prefix("Bearer token of this run"))
        .and_then(|line| line.rsplit(' ').next())
        .expect("the token is shown")
        .to_string();
    assert_eq!(token.len(), 64);

    assert_eq!(server.send(&Request::discover()).status, 401);
    assert_eq!(server.send(&Request::discover().token(&token)).status, 200);

    let (stdout, log) = server.stop();
    assert_eq!(stdout, "");
    assert_eq!(log.matches(&token).count(), 1, "the token is in the log");
}

#[test]
fn an_address_that_others_can_reach_needs_the_flag() {
    let (_directory, work) = project();
    std::fs::write(work.join("spikard.toml"), "").expect("mark the root");
    for host in ["0.0.0.0", "::", "192.0.2.1"] {
        let args = ["mcp", "--transport", "http", "--host", host, "--format", "json"];
        let output = run_cli(&work, &args);
        assert_eq!(output.status.code(), Some(2), "{host}");
        let error = &document(&output)["error"];
        assert_eq!(error["code"], "usage_error", "{host}");
        let hint = error["hint"].as_str().expect("a hint");
        assert!(hint.contains("--allow-non-loopback"), "{hint}");
    }
}

/// The HTTP transport leaves stdout free, so a server that does not start reports the document there.
#[test]
fn an_address_in_use_is_reported_as_a_document() {
    let (_directory, work) = project();
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = taken.local_addr().expect("the address").port().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args([
            "mcp",
            "--transport",
            "http",
            "--port",
            &port,
            "--format",
            "json",
            "--root",
        ])
        .arg(&work)
        .env(TOKEN_VARIABLE, TOKEN)
        .output()
        .expect("spikard should start");
    assert_eq!(output.status.code(), Some(1));
    let error = &document(&output)["error"];
    assert_eq!(error["code"], "internal_error");
    assert!(
        error["message"].as_str().is_some_and(|text| text.contains(&port)),
        "{error}"
    );
    assert_ne!(error["causes"], json!([]), "{error}");
    assert!(
        error["hint"].as_str().is_some_and(|hint| hint.contains("--port")),
        "{error}"
    );
}

/// The flag lifts the restriction on the address, not the need for a usable token.
#[test]
fn an_unusable_token_stops_the_start() {
    let (_directory, work) = project();
    for token in ["", "changeme"] {
        let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
            .args(["mcp", "--transport", "http", "--host", "0.0.0.0", "--port", "0"])
            .args(["--allow-non-loopback", "--format", "json", "--root"])
            .arg(&work)
            .env(TOKEN_VARIABLE, token)
            .output()
            .expect("spikard should start");
        assert_eq!(output.status.code(), Some(2), "{token:?}");
        assert_eq!(document(&output)["error"]["code"], "usage_error", "{token:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(token.is_empty() || !stderr.contains(token), "{stderr}");
    }
}
