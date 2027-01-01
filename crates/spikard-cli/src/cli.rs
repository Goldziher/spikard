//! Command line adapter of the operations.
//!
//! A command parses its request type, calls the operation and prints the result, either as text or as
//! the JSON document that the matching MCP tool returns.

use crate::doctor::{CheckOutcome, DoctorReport};
#[cfg(feature = "mcp-http")]
use crate::mcp::{BearerToken, TokenError};
#[cfg(feature = "mcp")]
use crate::mcp::{ListenAddress, McpServerError, NonLoopbackHost};
#[cfg(feature = "mcp")]
use crate::operations::Transport;
use crate::operations::{
    self, AsyncApiValidationSummary, DoctorRequest, ErrorCode, ErrorDocument, ErrorExplanation, ErrorReport,
    ExitStatus, ExplainErrorRequest, ExportToolsRequest, FeatureSummary, FeaturesRequest, FileReport,
    GenerateAsyncapiHandlersRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GenerateProjectRequest, GenerateProtobufRequest, GenerateSqlRequest, GenerationResult, InitProjectRequest,
    InitResult, Language, LanguageSupport, OperationError, SpecLocation, ToolExport, ValidateAsyncapiRequest,
    ValidateRequest, ValidationResult,
};
use crate::output::{emit, emit_error, install_diagnostics};
use crate::workspace::{Workspace, WorkspaceError};
use clap::error::ErrorKind;
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::ffi::OsString;
use std::fmt::{self, Write};
use std::io;
#[cfg(feature = "mcp")]
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use thiserror::Error;

/// Shown below `spikard --help`. The numbers are those of [`ExitStatus`].
const EXIT_CODES: &str = "\
Exit codes:
  0  success
  1  internal error, such as a failed write
  2  usage error, or a path outside the project root
  3  invalid input: a schema is missing, or a schema or spikard.toml is not valid
  4  stale output: generate --check found files that a run would change
  5  write conflict: files that spikard did not generate would be overwritten
  6  doctor found a failing check, or could run none

Diagnostics go to stderr. RUST_LOG sets their level.";

/// Spikard - High-performance HTTP framework with Rust core
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None, after_help = EXIT_CODES)]
struct Cli {
    /// How to print the result: text for people, or the JSON document that the MCP tool returns
    #[arg(long, global = true, value_enum, default_value_t)]
    format: OutputFormat,

    /// Project root: relative paths start here, and paths outside are refused (default: the closest
    /// directory with a spikard.toml, else the working directory; `mcp` asks the client instead of using the
    /// working directory, and `init --here` without `--dir` always uses the working directory)
    #[arg(long, global = true, value_name = "DIRECTORY")]
    root: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
pub(crate) enum OutputFormat {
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
    /// Generate code from schemas; without a subcommand, everything that spikard.toml lists
    Generate(GenerateArgs),
    /// Check whether code can be generated from a schema, and write nothing
    Validate(ValidateRequest),
    /// Deprecated spelling of `validate asyncapi`
    #[command(hide = true)]
    ValidateAsyncapi(ValidateAsyncapiRequest),
    /// Work with the tools that an application offers to agents
    Tools {
        #[command(subcommand)]
        command: ToolsCommand,
    },
    /// Find the language tools of a project and run its checks
    ///
    /// This is the only command that runs language toolchains. Tools come from the project
    /// (`node_modules/.bin`, `vendor/bin`, `.venv`) first and from `PATH` second.
    Doctor(DoctorRequest),
    /// Explain an error code: what it means and how to fix it
    Explain(ExplainErrorRequest),
    /// Show the languages, packages and generators that Spikard supports
    Features(FeaturesRequest),
}

#[derive(Subcommand, Debug)]
enum ToolsCommand {
    /// Print the tools of an `OpenAPI` document as MCP tool definitions
    ///
    /// Operations with the extension `x-spikard-tool` are tools. The output is the JSON document
    /// `{"tools": [...]}`, sorted by name. There is no output in the tool format of a model provider.
    Export(ExportToolsRequest),
}

#[derive(Args, Debug)]
struct GenerateArgs {
    #[command(flatten)]
    project: GenerateProjectRequest,

    #[command(subcommand)]
    target: Option<GenerateCommand>,
}

#[cfg(feature = "mcp")]
#[derive(Args, Debug)]
struct McpArgs {
    /// Transport for the MCP server
    #[arg(long, value_enum, default_value_t)]
    transport: Transport,

    /// IP address to listen on with the HTTP transport, or `localhost`
    ///
    /// The endpoint is `/mcp`. Every request needs the bearer token in `SPIKARD_MCP_TOKEN`. Without this
    /// variable the server generates a token for the run and prints it to stderr.
    #[arg(long, default_value_t = IpAddr::V4(Ipv4Addr::LOCALHOST), value_parser = parse_host)]
    host: IpAddr,

    /// Allow a `--host` that other machines can reach. The traffic, including the token, is not encrypted
    #[arg(long)]
    allow_non_loopback: bool,

    /// Port to listen on with the HTTP transport
    #[arg(long, default_value_t = 3001)]
    port: u16,
}

#[cfg(feature = "mcp")]
fn parse_host(host: &str) -> Result<IpAddr, &'static str> {
    if host.eq_ignore_ascii_case("localhost") {
        return Ok(Ipv4Addr::LOCALHOST.into());
    }
    host.parse().map_err(|_| "expected an IP address or `localhost`")
}

#[derive(Subcommand, Debug)]
enum GenerateCommand {
    /// Generate REST handlers from `OpenAPI` schemas
    Openapi(GenerateOpenapiRequest),
    /// Generate WebSocket and SSE handlers from an `AsyncAPI` schema (Rust, Python, TypeScript, Ruby)
    Asyncapi(GenerateAsyncapiHandlersRequest),
    /// Generate JSON-RPC 2.0 handlers from `OpenRPC` schemas
    Jsonrpc(GenerateJsonrpcRequest),
    /// Generate GraphQL types, resolvers, or schema (preview, outside the stability policy)
    Graphql(GenerateGraphqlRequest),
    /// Generate protobuf messages and gRPC services
    Protobuf(GenerateProtobufRequest),
    /// Preview: describe the routes of annotated SQL queries in JSON files, without handlers
    ///
    /// Writes `handlers.json` (routes), `openapi.json` (`OpenAPI` 3.1) and `spikard-sql.json` (a sidecar that
    /// maps routes to query functions). The files may change in any release. To get handler skeletons, pass
    /// `openapi.json` to `spikard generate openapi`. The database access is yours to write.
    Sql(GenerateSqlRequest),
}

/// Transport of a running MCP server.
#[cfg(feature = "mcp")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerTransport {
    /// Protocol messages on stdin and stdout
    Stdio,
    /// HTTP at this address; stdout stays free
    Http(ListenAddress),
}

#[cfg(feature = "mcp")]
impl fmt::Display for ServerTransport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stdio => formatter.write_str("stdio"),
            Self::Http(address) => write!(formatter, "http://{address}"),
        }
    }
}

/// Why a command failed.
#[derive(Debug, Error)]
pub enum CliError {
    /// The arguments do not parse, or ask for the help or the version
    #[error(transparent)]
    Arguments(#[from] clap::Error),

    /// The operation failed
    #[error(transparent)]
    Operation(#[from] OperationError),

    /// The doctor ran and its report, which is printed already, has failures
    #[error("{0}")]
    ChecksFailed(String),

    /// The schema is not valid, and its diagnostics are printed already
    #[error("{0}")]
    InvalidSpec(String),

    /// The MCP server did not start, or stopped with an error
    #[cfg(feature = "mcp")]
    #[error("Failed to start MCP server over {transport}")]
    Serve {
        /// Transport of the server
        transport: ServerTransport,
        /// Reason
        source: McpServerError,
    },

    /// The binary was built without the HTTP transport
    #[cfg(all(feature = "mcp", not(feature = "mcp-http")))]
    #[error("HTTP transport requires the 'mcp-http' feature; cannot listen on {address}")]
    NoHttpTransport {
        /// Requested address
        address: ListenAddress,
    },

    /// Other machines could reach the MCP server
    #[cfg(feature = "mcp")]
    #[error(transparent)]
    NonLoopbackHost(#[from] NonLoopbackHost),

    /// There is no usable token for the HTTP transport
    #[cfg(feature = "mcp-http")]
    #[error(transparent)]
    Token(#[from] TokenError),

    /// The process cannot start its async runtime
    #[cfg(feature = "mcp")]
    #[error("Failed to create Tokio runtime for MCP server")]
    Runtime(#[source] io::Error),

    /// The result cannot be written to stdout
    #[error("Failed to write the result to stdout")]
    Output(#[source] io::Error),

    /// The result cannot be turned into text or JSON
    #[error("Failed to format the result")]
    Format(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl From<WorkspaceError> for CliError {
    fn from(error: WorkspaceError) -> Self {
        Self::Operation(error.into())
    }
}

impl CliError {
    /// Exit code of the process.
    #[must_use]
    pub fn exit_status(&self) -> ExitStatus {
        match self {
            Self::ChecksFailed(_) => ExitStatus::ChecksFailed,
            _ => self.report().code.into(),
        }
    }

    /// Whether stdout holds a document already: a report with failures, or the messages of a server over stdio.
    const fn follows_a_document(&self) -> bool {
        match self {
            Self::ChecksFailed(_) | Self::InvalidSpec(_) => true,
            #[cfg(feature = "mcp")]
            Self::Serve { transport, .. } => matches!(transport, ServerTransport::Stdio),
            _ => false,
        }
    }

    /// Describe the failure for a program.
    #[must_use]
    #[allow(clippy::match_same_arms, reason = "a feature gate applies to a whole arm")]
    pub fn report(&self) -> ErrorReport {
        let code = match self {
            Self::Operation(error) => return error.report(),
            Self::Arguments(_) => ErrorCode::UsageError,
            Self::InvalidSpec(_) => ErrorCode::InvalidInput,
            #[cfg(feature = "mcp")]
            Self::NonLoopbackHost(_) => ErrorCode::UsageError,
            #[cfg(feature = "mcp-http")]
            Self::Token(TokenError::Unusable) => ErrorCode::UsageError,
            #[cfg(all(feature = "mcp", not(feature = "mcp-http")))]
            Self::NoHttpTransport { .. } => ErrorCode::UsageError,
            _ => ErrorCode::InternalError,
        };
        let hint = match self {
            Self::Arguments(_) => Some("`spikard <command> --help` lists the arguments."),
            #[cfg(feature = "mcp")]
            Self::NonLoopbackHost(_) => Some("Pass --allow-non-loopback if other machines should reach the server."),
            #[cfg(feature = "mcp-http")]
            Self::Token(TokenError::Unusable) => {
                Some("Set a longer token, or unset the variable to have one generated for the run.")
            }
            #[cfg(all(feature = "mcp", not(feature = "mcp-http")))]
            Self::NoHttpTransport { .. } => Some("Use --transport stdio, or a binary with the feature."),
            #[cfg(feature = "mcp")]
            Self::Serve {
                transport: ServerTransport::Http(_),
                ..
            } => Some(
                "If the address is in use, choose another with --host or --port, or stop the process that uses it.",
            ),
            // The report on stdout says what to correct.
            Self::ChecksFailed(_) | Self::InvalidSpec(_) => None,
            _ => Some(operations::INTERNAL_ERROR_HINT),
        };
        ErrorReport {
            code,
            message: self.to_string().trim_end().to_string(),
            causes: match self {
                // The message of the argument parser is complete.
                Self::Arguments(_) => Vec::new(),
                _ => operations::sources(self),
            },
            location: None,
            hint: hint.map(ToString::to_string),
        }
    }
}

/// Run the command line given by the process arguments, report a failure and return the exit code.
pub fn main() -> ExitCode {
    run_process(run_from)
}

/// Run the process arguments with `run`, and turn its result into output and an exit code.
pub(crate) fn run_process(run: impl FnOnce(Vec<OsString>) -> Result<(), CliError>) -> ExitCode {
    install_diagnostics();
    let args: Vec<OsString> = std::env::args_os().collect();
    match run(args.clone()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Arguments(error)) if !error.use_stderr() => match emit(error.to_string().trim_end()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(ExitStatus::InternalError.code()),
        },
        Err(error) => {
            report_failure(requested_format(&args), &error);
            ExitCode::from(error.exit_status().code())
        }
    }
}

/// Run a command line given as an argument list, program name first.
///
/// # Errors
///
/// Returns an error if the arguments do not parse, or the error of the command that ran.
pub fn run_from<I, T>(args: I) -> Result<(), CliError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    run(Cli::try_parse_from(args)?)
}

/// Find the output format in arguments that may not parse, because a usage error has to be a document too.
fn requested_format(args: &[OsString]) -> OutputFormat {
    let is_json = |value: Option<&OsString>| value.is_some_and(|value| value == "json");
    let json = args
        .iter()
        .take_while(|arg| *arg != "--")
        .enumerate()
        .any(|(index, arg)| arg == "--format=json" || (arg == "--format" && is_json(args.get(index + 1))));
    if json { OutputFormat::Json } else { OutputFormat::Text }
}

/// Print a failure: a message on stderr, or one JSON document on stdout if that holds none yet.
fn report_failure(format: OutputFormat, error: &CliError) {
    if format == OutputFormat::Json && !error.follows_a_document() {
        let document = ErrorDocument { error: error.report() };
        let written = to_json(&document).and_then(|json| emit(&json).map_err(CliError::Output));
        if written.is_ok() {
            return;
        }
    }
    emit_error(&failure_text(error));
}

fn failure_text(error: &CliError) -> String {
    let report = error.report();
    if matches!(error, CliError::Arguments(_)) {
        return report.message;
    }
    let mut text = format!("error: {}", report.message);
    for cause in &report.causes {
        text.push_str("\n  caused by: ");
        text.push_str(cause);
    }
    if let Some(location) = &report.location {
        let path = location.path.display();
        let _ = match (location.line, location.column, &location.pointer) {
            (Some(line), Some(column), _) => write!(text, "\n  at: {path}:{line}:{column}"),
            (_, _, Some(pointer)) => write!(text, "\n  at: {path}#{pointer}"),
            _ if text.contains(&path.to_string()) => Ok(()),
            _ => write!(text, "\n  at: {path}"),
        };
    }
    if let Some(hint) = &report.hint {
        text.push_str("\n  hint: ");
        text.push_str(hint);
    }
    text
}

fn run(cli: Cli) -> Result<(), CliError> {
    let format = cli.format;
    let root = cli.root.as_deref();
    match cli.command {
        Commands::Init(request) => {
            tracing::info!(name = request.name, language = %request.language, directory = %request.directory, "creating project");
            print_result(
                format,
                &operations::init_project(&init_workspace(root, &request)?, &request)?,
                init_text,
            )
        }
        #[cfg(feature = "mcp")]
        Commands::Mcp(args) => serve_mcp(root, &args),
        Commands::Generate(GenerateArgs { project, target }) => {
            let result = match target {
                Some(_) if project.has_options() => return Err(misplaced_options()),
                Some(target) => generate(&workspace(root)?, &target)?,
                None => {
                    tracing::info!("generating what spikard.toml lists");
                    operations::generate_project(&workspace(root)?, &project)?
                }
            };
            print_generation(format, &result)
        }
        Commands::Validate(request) => run_validate(format, &workspace(root)?, &request),
        Commands::ValidateAsyncapi(request) => {
            tracing::warn!(
                "`validate-asyncapi` is deprecated and goes away after this minor release: use `validate asyncapi`"
            );
            let summary = operations::validate_asyncapi(&workspace(root)?, &request)?;
            print_result(format, &summary, asyncapi_validation_text)
        }
        Commands::Tools {
            command: ToolsCommand::Export(request),
        } => print_result(
            format,
            &operations::export_tools(&workspace(root)?, &request)?,
            tools_text,
        ),
        Commands::Doctor(request) => run_doctor(format, &workspace(root)?, &request),
        Commands::Explain(request) => print_result(format, &operations::explain_error(&request), explanation_text),
        Commands::Features(request) => print_result(format, &operations::features(&request), features_text),
    }
}

/// `spikard generate --force openapi ...` would otherwise run without the option.
fn misplaced_options() -> CliError {
    let message = "`--dry-run`, `--check`, `--diff` and `--force` belong after the subcommand of `generate`";
    Cli::command().error(ErrorKind::ArgumentConflict, message).into()
}

/// Project root of a command that a person runs: `--root`, the project around the working directory, or
/// the working directory itself.
pub(crate) fn workspace(root: Option<&Path>) -> Result<Workspace, WorkspaceError> {
    if let Some(root) = root {
        return Workspace::at(root);
    }
    let current = current_directory()?;
    match Workspace::discover(&current) {
        Err(WorkspaceError::NoProjectRoot { .. }) => Workspace::at(&current),
        result => result,
    }
}

/// Project root of `init`. A project that is created here starts here. The root of a project around the working
/// directory would send its files, with `--force` over existing ones, to that other project.
fn init_workspace(root: Option<&Path>, request: &InitProjectRequest) -> Result<Workspace, WorkspaceError> {
    if root.is_none() && request.targets_root() {
        return Workspace::at(&current_directory()?);
    }
    workspace(root)
}

fn current_directory() -> Result<PathBuf, WorkspaceError> {
    std::env::current_dir().map_err(|source| WorkspaceError::UnusableRoot {
        path: PathBuf::from("."),
        source,
    })
}

fn generate(workspace: &Workspace, command: &GenerateCommand) -> Result<GenerationResult, OperationError> {
    match command {
        GenerateCommand::Openapi(request) => {
            tracing::info!(schema = %request.schema, language = request.options.language.map(Language::id), "generating OpenAPI handlers");
            operations::generate_openapi(workspace, request)
        }
        GenerateCommand::Asyncapi(request) => {
            tracing::info!(schema = %request.schema, language = request.options.language.map(Language::id), "generating AsyncAPI handlers");
            operations::generate_asyncapi_handlers(workspace, request)
        }
        GenerateCommand::Jsonrpc(request) => {
            tracing::info!(schema = %request.schema, language = request.options.language.map(Language::id), "generating JSON-RPC handlers");
            operations::generate_jsonrpc(workspace, request)
        }
        GenerateCommand::Graphql(request) => {
            tracing::info!(schema = %request.schema, language = request.options.language.map(Language::id), "generating GraphQL code");
            operations::generate_graphql(workspace, request)
        }
        GenerateCommand::Protobuf(request) => {
            tracing::info!(schema = %request.schema, language = request.options.language.map(Language::id), "generating Protobuf code");
            operations::generate_protobuf(workspace, request)
        }
        GenerateCommand::Sql(request) => {
            tracing::info!(queries = %request.queries, "generating handlers from SQL");
            operations::generate_sql(workspace, request)
        }
    }
}

fn run_doctor(format: OutputFormat, workspace: &Workspace, request: &DoctorRequest) -> Result<(), CliError> {
    let report = operations::doctor(workspace, request)?;
    print_result(format, &report, doctor_text)?;

    if report.checks_run() == 0 {
        return Err(CliError::ChecksFailed(
            "No check ran: install the tools listed above, or add the missing configuration".to_string(),
        ));
    }
    if !report.is_healthy() {
        return Err(CliError::ChecksFailed(format!(
            "{} of {} checks failed",
            report.checks_failed(),
            report.checks_run()
        )));
    }
    Ok(())
}

fn run_validate(format: OutputFormat, workspace: &Workspace, request: &ValidateRequest) -> Result<(), CliError> {
    tracing::debug!(kind = request.kind.id(), spec = %request.spec, "validating a schema");
    let result = operations::validate(workspace, request)?;
    print_result(format, &result, validation_text)?;
    if result.valid {
        Ok(())
    } else {
        Err(CliError::InvalidSpec(format!(
            "'{}' is not valid, errors: {}",
            result.path.display(),
            result.errors()
        )))
    }
}

/// Serve MCP. The working directory is no fallback for the project root: it belongs to whatever started the
/// server, and a connected model could write there.
#[cfg(feature = "mcp")]
fn serve_mcp(root: Option<&Path>, args: &McpArgs) -> Result<(), CliError> {
    let workspace = match root {
        Some(root) => Workspace::at(root),
        None => Workspace::discover(&current_directory()?),
    };
    match args.transport {
        Transport::Stdio => {
            let workspace = match workspace {
                Ok(workspace) => Some(workspace),
                // The client may name the root once it is connected.
                Err(WorkspaceError::NoProjectRoot { .. }) => None,
                Err(error) => return Err(error.into()),
            };
            serve(ServerTransport::Stdio, crate::mcp::start_mcp_server(workspace))
        }
        Transport::Http => {
            let address = if args.allow_non_loopback {
                ListenAddress::reachable(args.host, args.port)
            } else {
                ListenAddress::loopback(args.host, args.port)?
            };
            serve_mcp_http(workspace, address)
        }
    }
}

#[cfg(all(feature = "mcp", not(feature = "mcp-http")))]
#[allow(clippy::needless_pass_by_value, reason = "the same signature as with the feature")]
fn serve_mcp_http(_workspace: Result<Workspace, WorkspaceError>, address: ListenAddress) -> Result<(), CliError> {
    Err(CliError::NoHttpTransport { address })
}

#[cfg(feature = "mcp-http")]
fn serve_mcp_http(workspace: Result<Workspace, WorkspaceError>, address: ListenAddress) -> Result<(), CliError> {
    let workspace = workspace?;
    let token = if let Some(token) = BearerToken::from_environment()? {
        token
    } else {
        let token = BearerToken::generate()?;
        emit_error(&format!(
            "Bearer token of this run (set {} to choose one): {}",
            crate::MCP_TOKEN_VARIABLE,
            token.reveal()
        ));
        token
    };
    serve(
        ServerTransport::Http(address),
        crate::mcp::start_mcp_server_http(workspace, address, token),
    )
}

/// Run a server until it stops.
#[cfg(feature = "mcp")]
fn serve(transport: ServerTransport, server: impl Future<Output = Result<(), McpServerError>>) -> Result<(), CliError> {
    let runtime = tokio::runtime::Runtime::new().map_err(CliError::Runtime)?;
    let result = runtime
        .block_on(server)
        .map_err(|source| CliError::Serve { transport, source });
    // Dropping the runtime would wait for the thread that reads stdin until the client closes it.
    runtime.shutdown_background();
    result
}

/// Writes the text form of a result.
type TextOf<T> = fn(&mut String, &T) -> fmt::Result;

/// Print a result as text or as its JSON document.
fn print_result<T: Serialize>(format: OutputFormat, result: &T, text_of: TextOf<T>) -> Result<(), CliError> {
    let text = match format {
        OutputFormat::Text => {
            let mut text = String::new();
            text_of(&mut text, result).map_err(|error| CliError::Format(error.into()))?;
            text
        }
        OutputFormat::Json => to_json(result)?,
    };
    if text.is_empty() {
        return Ok(());
    }
    // The last line of a diff can be a space, which stands for an empty line.
    emit(text.trim_end_matches('\n')).map_err(CliError::Output)
}

/// Print the result of a generation. Code and diffs on stdout may go into a file, so their warnings go to
/// stderr.
pub(crate) fn print_generation(format: OutputFormat, result: &GenerationResult) -> Result<(), CliError> {
    if format == OutputFormat::Text
        && let Some(warnings) = inline_warnings(result)
    {
        emit_error(&warnings);
    }
    print_result(format, result, generation_text)
}

/// Warnings that the text form of `result` leaves out, because it is the generated code or the diff alone.
fn inline_warnings(result: &GenerationResult) -> Option<String> {
    ((result.inline_code.is_some() || result.diff.is_some()) && !result.warnings.is_empty())
        .then(|| format!("warning: {}", result.warnings.join("\nwarning: ")))
}

fn to_json<T: Serialize>(value: &T) -> Result<String, CliError> {
    serde_json::to_string_pretty(value).map_err(|error| CliError::Format(error.into()))
}

fn init_text(out: &mut String, result: &InitResult) -> fmt::Result {
    files_text(out, result.dry_run, &result.files, &result.warnings)?;
    if !result.dry_run {
        writeln!(out, "\nNext steps:")?;
        for (index, step) in result.next_steps.iter().enumerate() {
            writeln!(out, "  {}. {step}", index + 1)?;
        }
    }
    Ok(())
}

fn generation_text(out: &mut String, result: &GenerationResult) -> fmt::Result {
    if let Some(code) = &result.inline_code {
        return writeln!(out, "{code}");
    }
    if let Some(diff) = &result.diff {
        return out.write_str(diff);
    }
    if result.up_to_date == Some(true) {
        writeln!(out, "Up to date: {} files checked", result.files.len())?;
        return files_text(out, false, &[], &result.warnings);
    }
    files_text(out, result.dry_run, &result.files, &result.warnings)
}

fn files_text(out: &mut String, dry_run: bool, files: &[FileReport], warnings: &[String]) -> fmt::Result {
    if dry_run {
        writeln!(out, "Dry run, nothing was written:")?;
    }
    for file in files {
        writeln!(
            out,
            "{:<20} {} ({})",
            file.action.as_str(),
            file.path.display(),
            file.description
        )?;
    }
    for warning in warnings {
        writeln!(out, "warning: {warning}")?;
    }
    Ok(())
}

/// The text form of a tool list is the document itself, so that a redirect writes it to a file.
fn tools_text(out: &mut String, export: &ToolExport) -> fmt::Result {
    let document = serde_json::to_string_pretty(export).map_err(|_| fmt::Error)?;
    writeln!(out, "{document}")
}

fn explanation_text(out: &mut String, explanation: &ErrorExplanation) -> fmt::Result {
    let code = explanation.code.as_str();
    writeln!(out, "{code} (exit code {})\n", explanation.exit_code)?;
    writeln!(out, "{}\n\n{}\n", explanation.meaning, explanation.explanation)?;
    writeln!(out, "How to fix it:")?;
    for fix in &explanation.fixes {
        writeln!(out, "  - {fix}")?;
    }
    Ok(())
}

fn features_text(out: &mut String, summary: &FeatureSummary) -> fmt::Result {
    writeln!(out, "Spikard {} - High-performance HTTP framework\n", summary.version)?;
    writeln!(out, "Rust core:")?;
    language_text(out, &summary.core)?;
    writeln!(out, "\nLanguage bindings:")?;
    for binding in &summary.language_bindings {
        language_text(out, binding)?;
    }
    writeln!(out, "\nDocumentation: {}", summary.documentation_url)
}

fn language_text(out: &mut String, support: &LanguageSupport) -> fmt::Result {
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
    writeln!(out, "  {} [{}]: {}", support.name, notes.join(", "), support.install)
}

fn asyncapi_validation_text(out: &mut String, summary: &AsyncApiValidationSummary) -> fmt::Result {
    writeln!(out, "AsyncAPI schema is valid")?;
    writeln!(out, "  Spec Version: {}", summary.spec_version)?;
    writeln!(out, "  Title: {}", summary.title)?;
    writeln!(out, "  API Version: {}", summary.api_version)?;
    writeln!(out, "  Primary Protocol: {}", summary.primary_protocol)?;
    writeln!(out, "  Channels: {}", summary.channel_count)
}

fn validation_text(out: &mut String, result: &ValidationResult) -> fmt::Result {
    let version = result
        .spec_version
        .as_ref()
        .map_or_else(String::new, |version| format!(" {version}"));
    writeln!(
        out,
        "{}{version} schema is {}: {}",
        result.kind,
        if result.valid { "valid" } else { "not valid" },
        result.path.display()
    )?;
    for diagnostic in &result.diagnostics {
        writeln!(
            out,
            "{}: {}: {}",
            diagnostic.severity.as_str(),
            location_text(&diagnostic.location),
            diagnostic.message
        )?;
        if diagnostic.languages != result.languages {
            let languages: Vec<&str> = diagnostic.languages.iter().map(|language| language.id()).collect();
            writeln!(out, "  only for: {}", languages.join(", "))?;
        }
    }
    Ok(())
}

fn location_text(location: &SpecLocation) -> String {
    let path = location.path.display();
    match (location.line, location.column, &location.pointer) {
        (Some(line), Some(column), _) => format!("{path}:{line}:{column}"),
        (_, _, Some(pointer)) => format!("{path}#{pointer}"),
        _ => path.to_string(),
    }
}

fn doctor_text(out: &mut String, report: &DoctorReport) -> fmt::Result {
    writeln!(out, "Project: {}", report.project_dir.display())?;
    for language in &report.languages {
        writeln!(out, "\n{}", language.language)?;
        writeln!(out, "  Tools:")?;
        for tool in &language.tools {
            match &tool.path {
                Some(path) => writeln!(out, "    [found] {} ({})", tool.name, path.display())?,
                None => writeln!(out, "    [missing] {} (not found)", tool.name)?,
            }
        }
        writeln!(out, "  Checks:")?;
        for check in &language.checks {
            match &check.outcome {
                CheckOutcome::Passed => writeln!(out, "    [passed] {}", check.command)?,
                CheckOutcome::Failed { output } => {
                    writeln!(out, "    [failed] {}", check.command)?;
                    for line in output.lines() {
                        writeln!(out, "        {line}")?;
                    }
                }
                CheckOutcome::NotRun { reason } => {
                    writeln!(out, "    [skipped] {} (not run: {reason})", check.command)?;
                }
            }
        }
    }
    writeln!(
        out,
        "\n{} checks ran, {} failed",
        report.checks_run(),
        report.checks_failed()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Collect the commands that run without a further subcommand, as space separated paths.
    fn leaf_commands(command: &clap::Command, parent: &str, leaves: &mut BTreeSet<String>) {
        for subcommand in command.get_subcommands() {
            let path = format!("{parent} {}", subcommand.get_name()).trim_start().to_string();
            if subcommand.has_subcommands() {
                leaf_commands(subcommand, &path, leaves);
            }
            if !subcommand.is_subcommand_required_set() && !subcommand.is_hide_set() {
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

    #[test]
    fn only_the_deprecated_alias_is_hidden() {
        let command = Cli::command();
        let hidden: Vec<&str> = command
            .get_subcommands()
            .filter(|command| command.is_hide_set())
            .map(clap::Command::get_name)
            .collect();
        assert_eq!(hidden, ["validate-asyncapi"]);
    }

    /// The `generate` subcommands, as they are after the parser completed them.
    fn generate_commands() -> Vec<clap::Command> {
        let mut command = Cli::command();
        command.build();
        let generate = command.find_subcommand("generate").expect("the generate command");
        let commands: Vec<clap::Command> = generate
            .get_subcommands()
            .filter(|command| command.get_name() != "help")
            .cloned()
            .collect();
        assert_eq!(commands.len(), 6);
        commands
    }

    #[test]
    fn every_generate_command_has_the_same_lang_and_out() {
        for option in ["lang", "out", "dry-run", "force"] {
            let mut meanings = BTreeSet::new();
            for command in generate_commands() {
                let name = command.get_name().to_string();
                let argument = command
                    .get_arguments()
                    .find(|argument| argument.get_long() == Some(option))
                    .unwrap_or_else(|| panic!("{name} has no --{option}"));
                assert!(!argument.is_hide_set(), "{name} hides --{option}");
                let help = argument.get_help().expect("the option is described").to_string();
                meanings.insert(format!(
                    "{:?} {:?} {:?} {:?} {help}",
                    argument.get_value_parser().type_id(),
                    argument.get_num_args(),
                    argument.get_value_names(),
                    argument.get_short(),
                ));
            }
            assert_eq!(meanings.len(), 1, "--{option} differs: {meanings:#?}");
        }
    }

    #[test]
    fn the_help_of_every_generate_command_lists_every_language() {
        let accepted: Vec<String> = Language::value_variants()
            .iter()
            .filter_map(ValueEnum::to_possible_value)
            .map(|value| value.get_name().to_string())
            .collect();
        assert_eq!(accepted, Language::ALL.map(|language| language.id().to_string()));
        let expected = format!("[possible values: {}]", accepted.join(", "));

        for mut command in generate_commands() {
            // The long help has a line for each language, because some of them have a note.
            for (help, is_long) in [(command.render_help(), false), (command.render_long_help(), true)] {
                let help = help.to_string();
                let words = help.split_whitespace().collect::<Vec<_>>().join(" ");
                let (_, lang) = words.split_once("--lang").expect("the help shows --lang");
                let (lang, _) = lang.split_once("--out").expect("--out follows --lang");
                let is_complete = if is_long {
                    accepted.iter().all(|name| lang.contains(&format!("- {name}")))
                } else {
                    lang.contains(&expected)
                };
                assert!(is_complete, "{}: {lang}", command.get_name());
            }
        }
    }

    #[test]
    fn no_warning_is_lost_in_text_mode() {
        let result = |inline_code: Option<&str>| GenerationResult {
            dry_run: false,
            files: Vec::new(),
            inline_code: inline_code.map(ToString::to_string),
            up_to_date: None,
            diff: None,
            warnings: vec!["first".to_string(), "second".to_string()],
        };
        let text = |result: &GenerationResult| {
            let mut text = String::new();
            generation_text(&mut text, result).expect("write to a string");
            text
        };

        let inline = result(Some("code = 1"));
        assert_eq!(text(&inline), "code = 1\n");
        assert_eq!(
            inline_warnings(&inline).as_deref(),
            Some("warning: first\nwarning: second")
        );

        let files = result(None);
        assert_eq!(text(&files), "warning: first\nwarning: second\n");
        assert_eq!(inline_warnings(&files), None);

        let checked = GenerationResult {
            up_to_date: Some(true),
            ..result(None)
        };
        assert_eq!(
            text(&checked),
            "Up to date: 0 files checked\nwarning: first\nwarning: second\n"
        );

        let diff = GenerationResult {
            diff: Some("--- a/x\n".to_string()),
            ..result(None)
        };
        assert_eq!(text(&diff), "--- a/x\n");
        assert!(inline_warnings(&diff).is_some());
    }

    #[test]
    fn the_help_lists_every_exit_code() {
        for status in [
            ExitStatus::InternalError,
            ExitStatus::UsageError,
            ExitStatus::InvalidInput,
            ExitStatus::StaleOutput,
            ExitStatus::WriteConflict,
            ExitStatus::ChecksFailed,
        ] {
            let entry = format!("\n  {}  ", status.code());
            assert!(EXIT_CODES.contains(&entry), "{status:?}");
        }
    }

    #[test]
    fn the_format_is_found_in_arguments_that_do_not_parse() {
        for (args, format) in [
            (vec!["spikard", "--format", "json", "nope"], OutputFormat::Json),
            (vec!["spikard", "nope", "--format=json"], OutputFormat::Json),
            (vec!["spikard", "nope", "--format", "text"], OutputFormat::Text),
            (vec!["spikard", "nope", "--", "--format=json"], OutputFormat::Text),
        ] {
            let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
            assert_eq!(requested_format(&args), format, "{args:?}");
        }
    }
}
