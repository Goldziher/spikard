use crate::support::{Server, TestResult};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::{Message, client};

// Compiled here for the tests that the generator wrote, in `api/tests.rs`.
#[allow(
    unused,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    reason = "the lints of this workspace are not those of the generator"
)]
#[rustfmt::skip]
mod api;

#[test]
fn a_message_is_answered_by_the_handler_of_its_connection() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_asyncapi"), &[])?;
    let stream = TcpStream::connect(("127.0.0.1", server.port()))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let (mut socket, _) = client(format!("ws://127.0.0.1:{}/chat/tea", server.port()), stream)?;

    for (number, text) in [(1, "hello"), (2, "again")] {
        socket.send(Message::text(json!({ "text": text }).to_string()))?;
        let answer: Value = serde_json::from_str(socket.read()?.to_text()?)?;
        assert_eq!(answer, json!({ "text": format!("tea #{number}: {text}") }));
    }
    Ok(())
}
