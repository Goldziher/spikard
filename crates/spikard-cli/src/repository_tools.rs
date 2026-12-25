//! Command line of the generators that only the repository of Spikard uses: `AsyncAPI` fixtures and test
//! applications, and the PHP DTO classes.
//!
//! The example `repository-tools` runs it, so that neither `spikard` nor an installed package has these
//! commands: `cargo run -p spikard-cli --example repository-tools -- --help`.

use crate::cli::{CliError, OutputFormat, print_generation, run_process, workspace};
use crate::operations::repository::{
    self, AsyncapiBundleRequest, AsyncapiFixturesRequest, AsyncapiTestAppRequest, PhpDtoRequest,
};
use clap::{Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

/// Generators for the repository of Spikard
#[derive(Parser, Debug)]
#[command(name = "repository-tools", version)]
struct RepositoryTools {
    /// Directory that relative paths start in and that no path leaves
    #[arg(long, global = true, value_name = "DIRECTORY")]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Generate test fixtures from the messages of an `AsyncAPI` schema
    AsyncapiFixtures(AsyncapiFixturesRequest),
    /// Generate a test application for one language from an `AsyncAPI` schema
    AsyncapiTestApp(AsyncapiTestAppRequest),
    /// Generate the fixtures and the test applications of every language
    AsyncapiBundle(AsyncapiBundleRequest),
    /// Generate the PHP DTO classes
    PhpDto(PhpDtoRequest),
}

/// Run the command line given by the process arguments, report a failure and return the exit code.
#[must_use]
pub fn main() -> ExitCode {
    run_process(run_from)
}

/// Run a command line given as an argument list, program name first.
///
/// # Errors
///
/// Returns an error if the arguments do not parse, or the error of the generator that ran.
pub fn run_from<I, T>(args: I) -> Result<(), CliError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let RepositoryTools { root, command } = RepositoryTools::try_parse_from(args)?;
    let workspace = workspace(root.as_deref())?;
    let result = match command {
        Command::AsyncapiFixtures(request) => repository::asyncapi_fixtures(&workspace, &request),
        Command::AsyncapiTestApp(request) => repository::asyncapi_test_app(&workspace, &request),
        Command::AsyncapiBundle(request) => repository::asyncapi_bundle(&workspace, &request),
        Command::PhpDto(request) => repository::php_dto(&workspace, &request),
    }?;
    print_generation(OutputFormat::Text, &result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_consistent() {
        RepositoryTools::command().debug_assert();
    }
}
