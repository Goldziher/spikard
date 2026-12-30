//! The reference app in this process.

use std::net::SocketAddr;

use benchmark_harness::workload::{self, WorkloadSuite};
use tokio::net::TcpListener;

use crate::interpreter;
pub use crate::interpreter::Fault;

pub const fn no_fault(_route: &mut workload::Route) {}

/// Serve every route of the suite on a free port. The server stops with the test's runtime.
pub async fn start(suite: &WorkloadSuite, fault: Fault) -> SocketAddr {
    let router = interpreter::router(suite, fault);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    address
}
