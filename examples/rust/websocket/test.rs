use crate::support::{Server, TestResult};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::{Message, client};

#[test]
fn each_named_message_gets_a_greeting() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_websocket"), &[])?;
    let stream = TcpStream::connect(("127.0.0.1", server.port()))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let (mut socket, response) = client(format!("ws://127.0.0.1:{}/greetings", server.port()), stream)?;
    assert_eq!(response.status().as_u16(), 101);

    // The handler has no reply to a message without a name, so the next reply answers the next message.
    socket.send(Message::text(json!({ "ping": 1 }).to_string()))?;
    for name in ["Ada", "Grace"] {
        socket.send(Message::text(json!({ "name": name }).to_string()))?;
        let reply: Value = serde_json::from_str(socket.read()?.to_text()?)?;
        assert_eq!(reply, json!({ "greeting": format!("Hello, {name}!") }));
    }
    Ok(())
}
