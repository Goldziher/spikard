//! A request body that arrives slowly, stalls or breaks off, sent over a real connection.
//!
//! The clock is not paused, because the bytes pass through the operating system.

#[path = "common/raw_http.rs"]
#[allow(
    dead_code,
    reason = "this file sends a request in parts, which `Connection` does not do"
)]
mod raw_http;

use raw_http::serve;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{Handler, HandlerResult, HttpResponse, RequestData, Route, ServerConfig};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const WAIT_LIMIT: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(500);

/// Answers with the body of the request.
struct Echo;

impl Handler for Echo {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text(String::from_utf8_lossy(request.body()))) })
    }
}

/// `expects_json_body` decides which part of the server reads the body.
async fn server(expects_json_body: bool, server_timeout: Option<u64>, route_timeout: Option<u64>) -> SocketAddr {
    let route = Route {
        method: spikard_http::Method::Post,
        path: "/items".to_string(),
        handler_name: "echo".to_string(),
        expects_json_body,
        request_timeout_secs: route_timeout,
        ..Route::default()
    };
    let config = ServerConfig {
        response_headers_timeout_ms: server_timeout.map(|seconds| seconds * 1_000),
        ..ServerConfig::default()
    };
    let routes = vec![(route, Arc::new(Echo) as Arc<dyn Handler>)];
    serve(build_router_with_handlers_and_config(routes, config, Vec::new()).expect("router")).await
}

fn head(framing: &str) -> String {
    format!(
        "POST /items HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\n{framing}\r\n\r\n"
    )
}

/// Send `parts` with a pause between them.
async fn connect_and_send(address: SocketAddr, parts: &[&str]) -> TcpStream {
    let mut stream = TcpStream::connect(address).await.expect("connect");
    stream.set_nodelay(true).expect("no delay");
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        stream.write_all(part.as_bytes()).await.expect("write request");
    }
    stream
}

/// Read one response, which has a `Content-Length`. The server may keep a connection open whose request is incomplete.
async fn response(mut stream: TcpStream) -> String {
    let read = async {
        let mut received = Vec::new();
        while !is_complete(&received) {
            let size = stream.read_buf(&mut received).await.expect("read response");
            assert_ne!(size, 0, "closed early: {}", String::from_utf8_lossy(&received));
        }
        String::from_utf8(received).expect("a text response")
    };
    tokio::time::timeout(WAIT_LIMIT, read)
        .await
        .expect("a response in time")
}

fn is_complete(received: &[u8]) -> bool {
    let received = String::from_utf8_lossy(received);
    let Some((head, body)) = received.split_once("\r\n\r\n") else {
        return false;
    };
    let length: usize = head
        .to_ascii_lowercase()
        .lines()
        .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok())
        .expect("a Content-Length header");
    body.len() >= length
}

fn assert_problem(received: &str, status: u16, code: &str) {
    let (head, body) = received.split_once("\r\n\r\n").expect("a complete head");
    assert!(head.starts_with(&format!("HTTP/1.1 {status} ")), "{received}");
    assert!(
        head.to_ascii_lowercase()
            .contains("\r\ncontent-type: application/problem+json"),
        "{received}"
    );
    let problem: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
    assert_eq!(problem["code"], code, "{received}");
    assert_eq!(problem["status"], status, "{received}");
}

#[tokio::test]
async fn a_body_that_arrives_over_more_than_a_second_is_accepted() {
    let head_with_length = head("Content-Length: 15");
    let head_chunked = head("Transfer-Encoding: chunked");
    let with_length = [head_with_length.as_str(), r#"{"na"#, r#"me":"#, r#""slow"}"#];
    let chunked = [
        head_chunked.as_str(),
        "4\r\n{\"na\r\n",
        "4\r\nme\":\r\n",
        "7\r\n\"slow\"}\r\n0\r\n\r\n",
    ];

    for expects_json_body in [true, false] {
        for parts in [&with_length, &chunked] {
            let address = server(expects_json_body, Some(10), None).await;
            let start = Instant::now();

            let received = response(connect_and_send(address, parts).await).await;

            assert!(start.elapsed() > Duration::from_millis(1_400));
            assert!(received.starts_with("HTTP/1.1 200 "), "{received}");
            assert!(received.ends_with(r#"{"name":"slow"}"#), "{received}");
        }
    }
}

#[tokio::test]
async fn a_body_that_stalls_past_the_request_timeout_gets_408() {
    for (server_timeout, route_timeout) in [(Some(1), None), (None, Some(1))] {
        for (expects_json_body, framing) in [
            (true, "Content-Length: 100"),
            (true, "Transfer-Encoding: chunked"),
            (false, "Content-Length: 100"),
        ] {
            let address = server(expects_json_body, server_timeout, route_timeout).await;

            let received = response(connect_and_send(address, &[&head(framing)]).await).await;

            assert_problem(&received, 408, "request_timeout");
        }
    }
}

#[tokio::test]
async fn a_body_that_breaks_off_before_its_declared_length_gets_400() {
    for expects_json_body in [true, false] {
        let address = server(expects_json_body, None, None).await;
        let request = head("Content-Length: 100") + "{}";
        let mut stream = connect_and_send(address, &[&request]).await;
        stream.shutdown().await.expect("close the sending side");

        assert_problem(&response(stream).await, 400, "content_length_mismatch");
    }
}
