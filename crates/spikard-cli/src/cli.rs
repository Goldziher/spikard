//! Command line adapter of the operations.
//!
//! A command parses its request type, calls the operation and prints the result, either as text or as
//! the JSON document that the matching MCP tool returns.

use crate::doctor::{CheckOutcome, DoctorReport};
#[cfg(feature = "mcp")]
use crate::operations::Transport;
use crate::operations::{
    self, AsyncApiValidationSummary, CodegenOutcome, DoctorRequest, FeatureSummary, FeaturesRequest,
    GenerateAsyncapiBundleRequest, GenerateAsyncapiFixturesRequest, GenerateAsyncapiHandlersRequest,
    GenerateAsyncapiTestAppRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GeneratePhpDtoRequest, GenerateProtobufRequest, GenerateSqlRequest, InitProjectRequest, InitResponse,
    LanguageSupport, ValidateAsyncapiRequest,
};
use crate::output::{Stream, emit};
use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::ffi::OsString;
use std::fmt::Display;
use std::process::ExitCode;

/// Write one formatted line to stdout.
macro_rules! outln {
    () => {
        emit(Stream::Stdout, "")
    };
    ($($arg:tt)*) => {
        emit(Stream::Stdout, format_args!($($arg)*))
    };
}

/// Spikard - High-performance HTTP framework with Rust core
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Cli {
    /// How to print the result: text for people, or the JSON document that the MCP tool returns
    #[arg(long, global = true, value_enum, default_value_t)]
    format: OutputFormat,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
enum OutputFormat {
    #[default]
    Text,
    Json,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Initialize a new Spikard project
    Init(InitProjectRequest),
    /// Start the Spikard MCP server
    #[cfg(feature = "mcp")]
    Mcp(McpArgs),
    /// User-facing code generation entrypoints
    Generate {
        #[command(subcommand)]
        target: GenerateCommand,
    },
    /// Test-fixture generation helpers (used by the internal e2e suite)
    Testing {
        #[command(subcommand)]
        target: TestingCommand,
    },
    /// Validate an `AsyncAPI` specification
    ValidateAsyncapi(ValidateAsyncapiRequest),
    /// Find the language tools of a project and run its checks
    ///
    /// This is the only command that runs language toolchains. Tools come from the project
    /// (`node_modules/.bin`, `vendor/bin`, `.venv`) first and from `PATH` second.
    Doctor(DoctorRequest),
    /// Show the languages, packages and generators that Spikard supports
    Features(FeaturesRequest),
}

#[cfg(feature = "mcp")]
#[derive(clap::Args, Debug)]
struct McpArgs {
    /// Transport for the MCP server
    #[arg(long, value_enum, default_value_t)]
    transport: Transport,

    /// Host to bind when using HTTP transport
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// Port to bind when using HTTP transport
    #[arg(long, default_value_t = 3001)]
    port: u16,
}

#[derive(Subcommand, Debug)]
enum GenerateCommand {
    /// Generate REST handlers from `OpenAPI` schemas
    Openapi(GenerateOpenapiRequest),
    /// Generate `AsyncAPI` handler scaffolding (SSE/WebSocket)
    Asyncapi(GenerateAsyncapiHandlersRequest),
    /// Generate JSON-RPC 2.0 handlers from `OpenRPC` schemas
    Jsonrpc(GenerateJsonrpcRequest),
    /// Generate GraphQL types, resolvers, or schema
    Graphql(GenerateGraphqlRequest),
    /// Generate protobuf messages and gRPC services
    Protobuf(GenerateProtobufRequest),
    /// Generate PHP DTO classes (Request/Response) for Spikard integration
    PhpDto(GeneratePhpDtoRequest),
    /// Generate routes + `OpenAPI` + sidecar from annotated SQL queries (via scythe)
    Sql(GenerateSqlRequest),
}

#[derive(Subcommand, Debug)]
enum TestingCommand {
    /// AsyncAPI-specific fixture + harness generators
    Asyncapi {
        #[command(subcommand)]
        target: AsyncapiTestingTarget,
    },
}

#[derive(Subcommand, Debug)]
enum AsyncapiTestingTarget {
    /// Generate test fixtures from message schemas
    Fixtures(GenerateAsyncapiFixturesRequest),
    /// Generate test application for a specific language
    TestApp(GenerateAsyncapiTestAppRequest),
    /// Generate everything (fixtures + test apps for all languages)
    All(GenerateAsyncapiBundleRequest),
}

/// Run the command line given by the process arguments and report errors on stderr.
#[must_use]
pub fn main() -> ExitCode {
    match run_from_env() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            emit(Stream::Stderr, format_args!("{error:?}"));
            ExitCode::FAILURE
        }
    }
}

/// Run the command line given by the process arguments.
///
/// # Errors
///
/// Returns the error of the command that ran.
pub fn run_from_env() -> Result<()> {
    run(Cli::parse())
}

/// Run a command line given as an argument list, program name first.
///
/// # Errors
///
/// Returns an error if the arguments do not parse, or the error of the command that ran.
pub fn run_from<I, T>(args: I) -> Result<()>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    run(Cli::try_parse_from(args)?)
}

fn run(cli: Cli) -> Result<()> {
    let format = cli.format;
    match cli.command {
        Commands::Init(request) => init_project(format, request),
        #[cfg(feature = "mcp")]
        Commands::Mcp(args) => serve_mcp(&args),
        Commands::Generate { target } => generate(format, target),
        Commands::Testing {
            target: TestingCommand::Asyncapi { target },
        } => generate_test_assets(format, target),
        Commands::ValidateAsyncapi(request) => {
            let summary = operations::validate_asyncapi(&request)?;
            print_result(format, &summary, print_asyncapi_validation)
        }
        Commands::Doctor(request) => run_doctor(format, &request),
        Commands::Features(request) => print_result(format, &operations::features(&request), print_feature_summary),
    }
}

fn init_project(format: OutputFormat, request: InitProjectRequest) -> Result<()> {
    announce(
        format,
        "Creating new Spikard project...",
        &[
            ("Project name", &request.name),
            ("Language", &request.language),
            ("Directory", &request.directory.display()),
        ],
    );
    print_result(format, &operations::init_project(request)?, print_init_response)
}

fn generate(format: OutputFormat, command: GenerateCommand) -> Result<()> {
    let outcome = match command {
        GenerateCommand::Openapi(request) => operations::generate_openapi(request)?,
        GenerateCommand::Asyncapi(request) => {
            announce(
                format,
                "Generating handler scaffolding from AsyncAPI schema...",
                &[
                    ("Input", &request.schema.display()),
                    ("Language", &request.language),
                    ("Output", &request.output.display()),
                ],
            );
            operations::generate_asyncapi_handlers(request)?
        }
        GenerateCommand::Jsonrpc(request) => {
            announce(
                format,
                "Generating JSON-RPC 2.0 handlers from OpenRPC schema...",
                &[("Input", &request.schema.display()), ("Language", &request.language)],
            );
            operations::generate_jsonrpc(request)?
        }
        GenerateCommand::Graphql(request) => {
            announce(
                format,
                "Generating GraphQL code from schema...",
                &[
                    ("Input", &request.schema.display()),
                    ("Language", &request.language),
                    ("Target", &request.target.as_str()),
                ],
            );
            operations::generate_graphql(request)?
        }
        GenerateCommand::Protobuf(request) => {
            announce(
                format,
                "Generating protobuf code from schema...",
                &[
                    ("Input", &request.schema.display()),
                    ("Language", &request.language),
                    ("Target", &request.target.as_str()),
                    ("Output", &request.output.display()),
                ],
            );
            operations::generate_protobuf(request)?
        }
        GenerateCommand::PhpDto(request) => {
            announce(
                format,
                "Generating PHP DTO classes for Spikard...",
                &[("Output", &request.output.display())],
            );
            operations::generate_php_dto(&request)?
        }
        GenerateCommand::Sql(request) => {
            announce(
                format,
                "Generating handlers from annotated SQL...",
                &[
                    ("Queries", &request.queries.display()),
                    ("Output", &request.output.display()),
                ],
            );
            operations::generate_sql(request)?
        }
    };
    print_result(format, &outcome, print_codegen_outcome)
}

fn generate_test_assets(format: OutputFormat, target: AsyncapiTestingTarget) -> Result<()> {
    let outcome = match target {
        AsyncapiTestingTarget::Fixtures(request) => {
            announce(
                format,
                "Generating test fixtures from AsyncAPI schema...",
                &[
                    ("Input", &request.schema.display()),
                    ("Output", &request.output.display()),
                ],
            );
            operations::generate_asyncapi_fixtures(request)?
        }
        AsyncapiTestingTarget::TestApp(request) => {
            announce(
                format,
                "Generating test application from AsyncAPI schema...",
                &[
                    ("Input", &request.schema.display()),
                    ("Language", &request.language),
                    ("Output", &request.output.display()),
                ],
            );
            operations::generate_asyncapi_test_app(request)?
        }
        AsyncapiTestingTarget::All(request) => {
            announce(
                format,
                "Generating all assets from AsyncAPI schema...",
                &[
                    ("Input", &request.schema.display()),
                    ("Output", &request.output.display()),
                ],
            );
            operations::generate_asyncapi_bundle(request)?
        }
    };
    print_result(format, &outcome, print_codegen_outcome)
}

fn run_doctor(format: OutputFormat, request: &DoctorRequest) -> Result<()> {
    let report = operations::doctor(request)?;
    print_result(format, &report, print_doctor_report)?;

    if report.checks_run() == 0 {
        bail!("No check ran: install the tools listed above, or add the missing configuration");
    }
    if !report.is_healthy() {
        bail!("{} of {} checks failed", report.checks_failed(), report.checks_run());
    }
    Ok(())
}

#[cfg(feature = "mcp")]
fn serve_mcp(args: &McpArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("Failed to create Tokio runtime for MCP server")?;
    match args.transport {
        Transport::Stdio => runtime
            .block_on(crate::mcp::start_mcp_server())
            .map_err(|error| anyhow::anyhow!(error.to_string()))
            .context("Failed to start MCP server over stdio")?,
        Transport::Http => {
            #[cfg(not(feature = "mcp-http"))]
            {
                bail!(
                    "HTTP transport requires the 'mcp-http' feature; cannot listen on {}:{}",
                    args.host,
                    args.port
                );
            }

            #[cfg(feature = "mcp-http")]
            runtime
                .block_on(crate::mcp::start_mcp_server_http(&args.host, args.port))
                .map_err(|error| anyhow::anyhow!(error.to_string()))
                .with_context(|| format!("Failed to start MCP server over http://{}:{}", args.host, args.port))?;
        }
    }
    Ok(())
}

/// Print what is about to run. JSON output is one document, so it gets no progress lines.
fn announce(format: OutputFormat, title: &str, details: &[(&str, &dyn Display)]) {
    if format == OutputFormat::Json {
        return;
    }
    outln!("{title}");
    for (label, value) in details {
        outln!("  {label}: {value}");
    }
    outln!();
}

/// Print a result as text with `print_text`, or as its JSON document.
fn print_result<T: Serialize>(format: OutputFormat, result: &T, print_text: fn(&T)) -> Result<()> {
    match format {
        OutputFormat::Text => print_text(result),
        OutputFormat::Json => outln!(
            "{}",
            serde_json::to_string_pretty(result).context("Failed to serialize the result")?
        ),
    }
    Ok(())
}

fn print_init_response(response: &InitResponse) {
    outln!("✓ Project created successfully!");
    outln!();
    outln!("Created {} files:", response.files_created.len());
    for file in &response.files_created {
        outln!("  - {}", file.display());
    }
    outln!();
    outln!("Next steps:");
    for (i, step) in response.next_steps.iter().enumerate() {
        outln!("  {}. {}", i + 1, step);
    }
}

fn print_codegen_outcome(outcome: &CodegenOutcome) {
    match outcome {
        CodegenOutcome::InMemory(code) => outln!("{code}"),
        CodegenOutcome::Files(files) => {
            for asset in files {
                outln!("✓ Generated {} at {}", asset.description, asset.path.display());
            }
        }
    }
}

fn print_feature_summary(summary: &FeatureSummary) {
    outln!("Spikard {} - High-performance HTTP framework\n", summary.version);
    outln!("Rust core:");
    print_language_support(&summary.core);
    outln!("\nLanguage bindings:");
    for binding in &summary.language_bindings {
        print_language_support(binding);
    }
    outln!("\nDocumentation: {}", summary.documentation_url);
}

fn print_language_support(support: &LanguageSupport) {
    let mut notes = Vec::new();
    if let Some(tier) = support.tier {
        notes.push(tier.as_str());
    }
    if support.has_scaffold {
        notes.push("init");
    }
    if support.has_generator {
        notes.push("generate");
    }
    outln!("  {} [{}]: {}", support.name, notes.join(", "), support.install);
}

fn print_asyncapi_validation(summary: &AsyncApiValidationSummary) {
    outln!("✓ AsyncAPI schema is valid");
    outln!("  Spec Version: {}", summary.spec_version);
    outln!("  Title: {}", summary.title);
    outln!("  API Version: {}", summary.api_version);
    outln!("  Primary Protocol: {}", summary.primary_protocol);
    outln!("  Channels: {}", summary.channel_count);
    outln!("\nSchema validated successfully!");
}

fn print_doctor_report(report: &DoctorReport) {
    outln!("Project: {}", report.project_dir.display());
    for language in &report.languages {
        outln!("\n{}", language.language);
        outln!("  Tools:");
        for tool in &language.tools {
            match &tool.path {
                Some(path) => outln!("    ✓ {} ({})", tool.name, path.display()),
                None => outln!("    ✗ {} (not found)", tool.name),
            }
        }
        outln!("  Checks:");
        for check in &language.checks {
            match &check.outcome {
                CheckOutcome::Passed => outln!("    ✓ {}", check.command),
                CheckOutcome::Failed { output } => {
                    outln!("    ✗ {}", check.command);
                    for line in output.lines() {
                        outln!("        {line}");
                    }
                }
                CheckOutcome::NotRun { reason } => outln!("    - {} (not run: {reason})", check.command),
            }
        }
    }
    outln!(
        "\n{} checks ran, {} failed",
        report.checks_run(),
        report.checks_failed()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use std::collections::BTreeSet;

    /// Collect the commands without subcommands, as space separated paths.
    fn leaf_commands(command: &clap::Command, parent: &str, leaves: &mut BTreeSet<String>) {
        for subcommand in command.get_subcommands() {
            let path = format!("{parent} {}", subcommand.get_name()).trim_start().to_string();
            if subcommand.has_subcommands() {
                leaf_commands(subcommand, &path, leaves);
            } else {
                leaves.insert(path);
            }
        }
    }

    #[test]
    fn every_command_is_an_operation() {
        Cli::command().debug_assert();

        let mut commands = BTreeSet::new();
        leaf_commands(&Cli::command(), "", &mut commands);
        // `spikard mcp` serves the operations and is not one of them.
        commands.remove("mcp");

        let operations: BTreeSet<String> = operations::OPERATIONS
            .iter()
            .map(|operation| operation.command.to_string())
            .collect();
        assert_eq!(commands, operations);
    }
}
