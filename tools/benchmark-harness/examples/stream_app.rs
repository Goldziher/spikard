//! A Rust app that serves event streams, a WebSocket and JSON-RPC, for the stream workloads.
//!
//! The benchmark apps are otherwise generated. None of those serves streams, so this one is written by
//! hand, on the same handlers of spikard-http an application uses. The tests start it too.

#[path = "../tests/harness/streamer.rs"]
mod streamer;

use std::net::Ipv4Addr;

use streamer::Fault;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT")
        .expect("PORT is set")
        .parse()
        .expect("PORT is a number");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("the port is free");
    let fault = match std::env::args().nth(1).as_deref() {
        None => Fault::None,
        Some("drop-event") => Fault::DropEvent,
        Some(other) => panic!("unknown argument {other:?}"),
    };
    axum::serve(listener, streamer::router(fault))
        .await
        .expect("the server runs");
}
