//! Criterion benchmarks for the request path of the HTTP crate.
//!
//! Requests are driven through the router of `build_router_with_handlers_and_config`, in process and without
//! sockets, because the functions under test are private to the crate. A timing in `extract` or
//! `parse` therefore includes routing and the handler call; `extract/none/0` is that fixed cost. `stack`
//! compares it with axum, and adds one middleware at a time.
//!
//! No route is static: those are answered before routing. Every request is different, because a form
//! body seen among the last 256 is answered from a cache. Every benchmark asserts its result before it
//! is timed. Run them with `mise run bench:micro`, which also checks that none went missing.

#[path = "../../../spikard-core/benches/counting/mod.rs"]
mod counting;
mod extract;
mod parse;
mod router;
mod serialize;
mod stack;
mod support;

use criterion::{criterion_group, criterion_main};

criterion_group!(
    hot_paths,
    router::benches,
    extract::benches,
    parse::benches,
    serialize::benches,
    stack::benches
);
criterion_main!(hot_paths);
