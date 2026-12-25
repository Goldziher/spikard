//! Terminal output of the command line adapter.
//!
//! The MCP server speaks JSON-RPC on stdout, so library code must not print. Only the command
//! line adapter writes to the terminal, and only through this module.

use std::io::{self, IsTerminal, Write};
use tracing_subscriber::EnvFilter;

/// Diagnostics that are shown when `RUST_LOG` is not set.
const DEFAULT_FILTER: &str = "warn,spikard_cli=info";

/// Write a document or text to stdout.
///
/// # Errors
///
/// Returns an error if stdout cannot be written. A reader that closes the pipe early, such as `head`,
/// is not an error.
pub fn emit(text: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    ignore_closed_pipe(writeln!(stdout, "{text}").and_then(|()| stdout.flush()))
}

/// Write a message for the user to stderr. There is nowhere left to report that this failed.
pub fn emit_error(text: &str) {
    let _ = writeln!(io::stderr().lock(), "{text}");
}

fn ignore_closed_pipe(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// Send diagnostics to stderr, filtered by `RUST_LOG`.
pub fn install_diagnostics() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    // Fails only if the process has a subscriber already, which then keeps receiving the events.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr)
        .with_ansi(io::stderr().is_terminal())
        .without_time()
        .with_target(false)
        .try_init();
}
