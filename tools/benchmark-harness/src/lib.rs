//! Runs the workloads in `testing_data/bench/workloads.json` against a benchmark app.
//!
//! [`run::verify`] sends a few requests of a workload and compares the responses with the expected ones.
//! Load can only be generated for the [`run::VerifiedWorkload`] it returns, so an app that answers
//! wrongly gets no numbers. [`stream`] drives what oha cannot: event streams, WebSocket and JSON-RPC.
//! [`results`] holds what a run writes, under a versioned schema, and [`page`]
//! renders the docs page from it.

pub mod apps;
pub mod assertion;
pub mod cgroup;
pub mod client;
pub mod cores;
mod error;
pub mod host;
pub mod oha;
pub mod overhead;
pub mod page;
pub mod process;
pub mod profile;
pub mod results;
pub mod run;
mod schema;
pub mod smoke;
pub mod statistics;
pub mod stream;
pub mod template;
pub mod workload;

pub use error::Error;
