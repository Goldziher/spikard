//! A benchmark app in Rust that reads the workload file when it starts instead of being generated from it.
//!
//! The tests start it as the harness starts the generated apps. With the argument `wrong-answer` it
//! answers `plain-text` wrongly.

#[path = "../tests/harness/interpreter.rs"]
mod interpreter;

use std::net::Ipv4Addr;

use benchmark_harness::workload::{Reply, Route, WorkloadSuite};
use tokio::net::TcpListener;

const fn no_fault(_route: &mut Route) {}

fn wrong_answer(route: &mut Route) {
    if route.id == "plain-text" {
        route.handler.respond = Reply::Text("Bye, ${query.n}".to_string());
    }
}

#[tokio::main]
async fn main() {
    let fault: interpreter::Fault = match std::env::args().nth(1).as_deref() {
        None => no_fault,
        Some("wrong-answer") => wrong_answer,
        Some(other) => panic!("unknown argument {other:?}"),
    };
    let port: u16 = std::env::var("PORT")
        .expect("PORT is set")
        .parse()
        .expect("PORT is a number");
    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .await
        .expect("the port is free");
    axum::serve(listener, interpreter::router(&suite, fault))
        .await
        .expect("the server runs");
}
