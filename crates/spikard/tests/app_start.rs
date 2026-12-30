//! `App::start` returns a handle for the server that it started.

#[path = "../../spikard-http/tests/common/raw_http.rs"]
#[allow(dead_code, reason = "these tests serve with `App::start`")]
mod raw_http;

use raw_http::Connection;
use spikard::{App, AppError, HttpResponse, RequestContext, ServerConfig, ServerState, get};

fn app(port: u16) -> App {
    let mut app = App::new().config(ServerConfig {
        host: "127.0.0.1".to_string(),
        port,
        ..ServerConfig::default()
    });
    app.route(get("/hello"), |_context: RequestContext| async {
        Ok(HttpResponse::text("hello"))
    })
    .expect("a valid route");
    app
}

#[tokio::test]
async fn the_handle_has_the_address_and_stops_the_server() {
    let server = app(0).start().await.expect("a free port");
    assert_eq!(server.state(), ServerState::Ready);

    let request = "GET /hello HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let mut client = Connection::open(server.local_addr(), request).await;
    assert_eq!(client.status(), "200");
    client.read_until("hello").await;

    server.shutdown().await.expect("nothing is in progress");
}

#[tokio::test]
async fn an_address_that_is_in_use_is_an_error_with_its_cause() {
    let first = app(0).start().await.expect("a free port");
    let address = first.local_addr();
    let cause = std::net::TcpListener::bind(address)
        .expect_err("the port is in use")
        .to_string();

    let error = app(address.port()).start().await.expect_err("the port is in use");

    assert!(
        matches!(&error, AppError::Server(message) if *message == format!("cannot bind {address}: {cause}")),
        "{error}"
    );
}
