//! The workload file, the gate before the load, the result file and a whole comparison, against real
//! spikard servers.
//!
//! One test binary, because it links the whole server.

mod app;
mod example;
mod gate;
mod interpreter;
mod overhead;
mod page;
mod results;
mod smoke;
mod stream;
mod streamer;
mod workloads;
