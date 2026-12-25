//! Runs the workloads in `testing_data/bench/workloads.json` against a benchmark app.
//!
//! [`run::verify`] sends a few requests of a workload and compares the responses with the expected ones.
//! Load can only be generated for the [`run::VerifiedWorkload`] it returns, so an app that answers
//! wrongly gets no numbers. [`results`] holds what a run writes, under a versioned schema.

pub mod assertion;
pub mod client;
mod error;
pub mod host;
pub mod results;
pub mod run;
mod schema;
pub mod statistics;
pub mod template;
pub mod workload;

pub use error::Error;
