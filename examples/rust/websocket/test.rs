use crate::support::{Server, TestResult};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::{Message, WebSocket, client};

/// Open a connection and read the question that every client gets first.
fn connect(server: &Server) -> TestResult<WebSocket<TcpStream>> {
    let stream = TcpStream::connect(("127.0.0.1", server.port()))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let (mut socket, response) = client(format!("ws://127.0.0.1:{}/greetings", server.port()), stream)?;
    assert_eq!(response.status().as_u16(), 101);
    assert_eq!(read(&mut socket)?, json!({ "question": "What is your name?" }));
    Ok(socket)
}

fn read(socket: &mut WebSocket<TcpStream>) -> TestResult<Value> {
    Ok(serde_json::from_str(socket.read()?.to_text()?)?)
}

fn ask(socket: &mut WebSocket<TcpStream>, message: &Value) -> TestResult<Value> {
    socket.send(Message::text(message.to_string()))?;
    read(socket)
}

#[test]
fn each_named_message_gets_a_greeting() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_websocket"), &[])?;
    let mut socket = connect(&server)?;

    let refused = ask(&mut socket, &json!({ "ping": 1 }))?;
    assert_eq!(refused, json!({ "error": "Send an object with a name" }));
    for (number, name) in [(1, "Ada"), (2, "Grace")] {
        let reply = ask(&mut socket, &json!({ "name": name }))?;
        assert_eq!(
            reply,
            json!({ "greeting": format!("Hello, {name}!"), "number": number })
        );
    }
    Ok(())
}

#[test]
fn every_client_has_a_count_of_its_own() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_websocket"), &[])?;

    for name in ["Ada", "Grace"] {
        let reply = ask(&mut connect(&server)?, &json!({ "name": name }))?;
        assert_eq!(reply["number"], 1);
    }
    Ok(())
}
