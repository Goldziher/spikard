//! Criterion benchmarks for the transport-agnostic hot paths: validation and problem details.
//!
//! Inputs rotate through a pool, so a cache keyed on the last few values cannot answer for the code
//! under test, and every benchmark asserts its result before it is timed. Run them with
//! `mise run bench:micro`, which also checks that none went missing.

#[path = "../counting/mod.rs"]
mod counting;
mod serialize;
mod validate;

use criterion::{criterion_group, criterion_main};

/// Inputs per pool. `jsonschema` remembers the last 16 format checks of a thread, so a pool of that
/// size or smaller would measure its cache.
const POOL_SIZE: usize = 32;

criterion_group!(hot_paths, validate::benches, serialize::benches);
criterion_main!(hot_paths);
