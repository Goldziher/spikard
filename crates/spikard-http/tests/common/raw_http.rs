//! A server on a free port and a client that works on bytes, so a test sees the exact answer to a handshake.
//!
//! Included by path from the test binaries that use it.

// Each test binary that includes this file uses a different part of it.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Serve `router` until the test ends.
pub async fn serve(router: axum::Router) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("free port");
    let address = listener.local_addr().expect("local address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    address
}

/// An open connection with everything that the server sent so far.
pub struct Connection {
    stream: TcpStream,
    pub received: String,
}

impl Connection {
    /// Send `request` and wait for the head of the response.
    pub async fn open(address: SocketAddr, request: &str) -> Self {
        let mut stream = TcpStream::connect(address).await.expect("connect");
        stream.write_all(request.as_bytes()).await.expect("write request");
        let mut connection = Self {
            stream,
            received: String::new(),
        };
        connection.read_until("\r\n\r\n").await;
        connection
    }

    pub fn status(&self) -> &str {
        self.received.split(' ').nth(1).expect("status line")
    }

    pub async fn read_until(&mut self, text: &str) {
        let read = async {
            let mut buffer = [0; 4096];
            while !self.received.contains(text) {
                let size = self.stream.read(&mut buffer).await.expect("read response");
                assert_ne!(size, 0, "closed before {text:?}: {}", self.received);
                self.received.push_str(&String::from_utf8_lossy(&buffer[..size]));
            }
        };
        tokio::time::timeout(WAIT_LIMIT, read).await.expect("response in time");
    }
}

/// Repeat `request` until it gets `status`. The server needs a moment to see that a client went away.
pub async fn open_until(address: SocketAddr, request: &str, status: &str) -> Connection {
    let retry = async {
        loop {
            let connection = Connection::open(address, request).await;
            if connection.status() == status {
                return connection;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(WAIT_LIMIT, retry).await.expect("status in time")
}
