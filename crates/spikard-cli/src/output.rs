//! Terminal output of the command line adapter.
//!
//! The MCP server speaks JSON-RPC on stdout, so library code must not print. Only the command
//! line adapter writes to the terminal, and only through [`emit`].

use std::fmt::Display;

/// Stream that [`emit`] writes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// Command results and progress.
    Stdout,
    /// Diagnostics.
    Stderr,
}

/// Write one line to `stream`.
#[expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "this is the only function that writes command line output"
)]
pub fn emit(stream: Stream, line: impl Display) {
    match stream {
        Stream::Stdout => println!("{line}"),
        Stream::Stderr => eprintln!("{line}"),
    }
}
