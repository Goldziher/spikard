//! Generators that only the repository of Spikard uses. An example is neither installed nor published.

use std::process::ExitCode;

fn main() -> ExitCode {
    spikard_cli::repository_tools::main()
}
