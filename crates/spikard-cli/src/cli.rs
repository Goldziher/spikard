//! Spikard CLI – user-facing code generation + testing helpers

use crate::app;
use crate::codegen::{
    self, CodegenOutcome, CodegenRequest, CodegenTargetKind, DtoConfig, GeneratedAsset, NodeDtoStyle, PythonDtoStyle,
    RubyDtoStyle, SchemaKind, TargetLanguage,
};
use crate::doctor::{self, CheckOutcome, DoctorReport, DoctorRequest};
use crate::init::{InitRequest, InitResponse};
use crate::output::{Stream, emit};
use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use scythe_core::dialect::SqlDialect;
use spikard_codegen::sql::DecimalMode;
use std::ffi::OsString;
use std::path::PathBuf;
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
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Initialize a new Spikard project
    Init(InitArgs),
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
    ValidateAsyncapi {
        /// Path to `AsyncAPI` schema file (JSON or YAML)
        schema: PathBuf,
    },
    /// Find the language tools of a project and run its checks
    ///
    /// This is the only command that runs language toolchains. Tools come from the project
    /// (`node_modules/.bin`, `vendor/bin`, `.venv`) first and from `PATH` second.
    Doctor(DoctorArgs),
    /// Show information about Spikard
    Features,
}

#[derive(Args, Debug)]
struct InitArgs {
    /// Name of the project to create
    name: String,

    /// Target programming language
    #[arg(long, short = 'l', default_value = "python")]
    lang: InitLanguage,

    /// Directory where the project will be created (default: current directory)
    #[arg(long, short = 'd', default_value = ".")]
    dir: PathBuf,
}

#[derive(Args, Debug)]
struct DoctorArgs {
    /// Root of the project to check
    #[arg(long, short = 'd', default_value = ".")]
    dir: PathBuf,

    /// Language to check (default: every language with a manifest in the project). Repeat for multiple.
    #[arg(long, short = 'l')]
    lang: Vec<GenerateLanguage>,
}

#[cfg(feature = "mcp")]
#[derive(Args, Debug)]
struct McpArgs {
    /// Transport for the MCP server
    #[arg(long, default_value = "stdio")]
    transport: String,

    /// Host to bind when using HTTP transport
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// Port to bind when using HTTP transport
    #[arg(long, default_value_t = 3001)]
    port: u16,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum InitLanguage {
    #[value(name = "python")]
    Python,
    #[value(name = "typescript")]
    TypeScript,
    #[value(name = "rust")]
    Rust,
    #[value(name = "ruby")]
    Ruby,
    #[value(name = "php")]
    Php,
    #[value(name = "elixir")]
    Elixir,
}

impl From<InitLanguage> for TargetLanguage {
    fn from(lang: InitLanguage) -> Self {
        match lang {
            InitLanguage::Python => Self::Python,
            InitLanguage::TypeScript => Self::TypeScript,
            InitLanguage::Rust => Self::Rust,
            InitLanguage::Ruby => Self::Ruby,
            InitLanguage::Php => Self::Php,
            InitLanguage::Elixir => Self::Elixir,
        }
    }
}

#[derive(Subcommand, Debug)]
enum GenerateCommand {
    /// Generate REST handlers from `OpenAPI` schemas
    Openapi(OpenapiArgs),
    /// Generate `AsyncAPI` handler scaffolding (SSE/WebSocket)
    Asyncapi(AsyncapiHandlerArgs),
    /// Generate JSON-RPC 2.0 handlers from `OpenRPC` schemas
    Jsonrpc(JsonrpcArgs),
    /// Generate GraphQL types, resolvers, or schema
    Graphql(GraphqlArgs),
    /// Generate protobuf messages and gRPC services
    Protobuf(ProtobufArgs),
    /// Generate PHP DTO classes (Request/Response) for Spikard integration
    PhpDto(PhpDtoArgs),
    /// Generate routes + OpenAPI + sidecar from annotated SQL queries (via scythe)
    Sql(SqlArgs),
}

#[derive(Args, Debug)]
struct SqlArgs {
    /// Directory (or single file) holding `.sql` query files annotated with
    /// `-- @http <METHOD> <PATH>` etc.
    queries: PathBuf,

    /// Path(s) to schema DDL — accepts files or directories. Repeat for multiple.
    #[arg(long = "schema", required = true)]
    schema: Vec<PathBuf>,

    /// SQL dialect (postgresql, mysql, sqlite, mssql, oracle, redshift, snowflake)
    #[arg(long, default_value = "postgresql")]
    dialect: SqlDialectArg,

    /// Output directory (created if missing).
    #[arg(long, short = 'o', default_value = "generated")]
    output: PathBuf,

    /// Target languages for sidecar entries. Repeat for multiple.
    #[arg(long = "lang", num_args = 1..)]
    lang: Vec<GenerateLanguage>,

    /// How to render the `decimal` neutral type. `string-pattern` (default)
    /// is lossless; `number` is lossy but ergonomic.
    #[arg(long, default_value = "string-pattern")]
    decimal_mode: DecimalModeArg,

    /// Fail on unrecognised neutral types instead of falling back to any-JSON.
    #[arg(long, default_value_t = false)]
    strict: bool,

    /// Skip emitting the OpenAPI 3.1 spec alongside routes + sidecar.
    #[arg(long = "no-openapi", default_value_t = false)]
    no_openapi: bool,

    /// API title for the OpenAPI spec.
    #[arg(long, default_value = "Generated API")]
    api_title: String,

    /// API version for the OpenAPI spec.
    #[arg(long, default_value = "0.1.0")]
    api_version: String,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SqlDialectArg {
    #[value(name = "postgresql", alias = "postgres", alias = "redshift", alias = "cockroachdb")]
    PostgreSQL,
    #[value(name = "mysql", alias = "mariadb")]
    MySQL,
    #[value(name = "sqlite")]
    SQLite,
    #[value(name = "mssql", alias = "sqlserver")]
    MsSql,
    #[value(name = "oracle")]
    Oracle,
    #[value(name = "snowflake")]
    Snowflake,
}

impl From<SqlDialectArg> for SqlDialect {
    fn from(d: SqlDialectArg) -> Self {
        match d {
            SqlDialectArg::PostgreSQL => SqlDialect::PostgreSQL,
            SqlDialectArg::MySQL => SqlDialect::MySQL,
            SqlDialectArg::SQLite => SqlDialect::SQLite,
            SqlDialectArg::MsSql => SqlDialect::MsSql,
            SqlDialectArg::Oracle => SqlDialect::Oracle,
            SqlDialectArg::Snowflake => SqlDialect::Snowflake,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum DecimalModeArg {
    #[value(name = "string-pattern")]
    StringPattern,
    #[value(name = "number")]
    Number,
}

impl From<DecimalModeArg> for DecimalMode {
    fn from(m: DecimalModeArg) -> Self {
        match m {
            DecimalModeArg::StringPattern => DecimalMode::StringPattern,
            DecimalModeArg::Number => DecimalMode::Number,
        }
    }
}

#[derive(Args, Debug)]
struct OpenapiArgs {
    /// Path to `OpenAPI` schema file (JSON or YAML)
    schema: PathBuf,

    /// Target language for code generation
    #[arg(long, short = 'l', default_value = "python")]
    lang: GenerateLanguage,

    /// Output file path (prints to stdout if not specified)
    #[arg(long, short = 'o')]
    output: Option<PathBuf>,

    /// DTO implementation for the selected language (defaults per language)
    #[arg(long = "dto", value_enum)]
    dto: Option<DtoArg>,
}

#[derive(Args, Debug)]
struct AsyncapiHandlerArgs {
    /// Path to `AsyncAPI` schema file (JSON or YAML)
    schema: PathBuf,

    /// Target language for handler scaffolding
    #[arg(long, short = 'l')]
    lang: GenerateLanguage,

    /// Output file path
    #[arg(long, short = 'o')]
    output: PathBuf,

    /// DTO implementation for the selected language (defaults per language)
    #[arg(long = "dto", value_enum)]
    dto: Option<DtoArg>,
}

#[derive(Args, Debug)]
struct JsonrpcArgs {
    /// Path to `OpenRPC` schema file (JSON or YAML)
    schema: PathBuf,

    /// Target language for handler scaffolding
    #[arg(long, short = 'l', default_value = "python")]
    lang: GenerateLanguage,

    /// Output file path (prints to stdout if not specified)
    #[arg(long, short = 'o')]
    output: Option<PathBuf>,
}

#[derive(Args, Debug)]
struct GraphqlArgs {
    /// Path to GraphQL schema file (.graphql, .gql, or .json for introspection)
    schema: PathBuf,

    /// Target language (python, typescript, rust, ruby, php)
    #[arg(long, short = 'l', default_value = "python")]
    lang: GenerateLanguage,

    /// Output file path (prints to stdout if not specified)
    #[arg(long, short = 'o')]
    output: Option<PathBuf>,

    /// Target specific features (all, types, resolvers, schema)
    #[arg(long, default_value = "all")]
    target: String,
}

#[derive(Args, Debug)]
struct ProtobufArgs {
    /// Path to .proto schema file
    schema: PathBuf,

    /// Target language (python, typescript, ruby, php)
    #[arg(long, short = 'l', default_value = "python")]
    lang: GenerateLanguage,

    /// Output file path
    #[arg(long, short = 'o')]
    output: PathBuf,

    /// Target: all, messages, or services
    #[arg(long, default_value = "all")]
    target: String,

    /// Additional import directories used to resolve imported .proto files
    #[arg(long = "include")]
    include: Vec<PathBuf>,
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
    Fixtures(AsyncFixtureArgs),
    /// Generate test application for a specific language
    TestApp(AsyncTestAppArgs),
    /// Generate everything (fixtures + test apps for all languages)
    All(AsyncAllArgs),
}

#[derive(Args, Debug)]
struct AsyncFixtureArgs {
    /// Path to `AsyncAPI` schema file (JSON or YAML)
    schema: PathBuf,
    /// Output directory for fixtures (default: `testing_data`/)
    #[arg(long, short = 'o', default_value = "testing_data")]
    output: PathBuf,
}

#[derive(Args, Debug)]
struct AsyncTestAppArgs {
    /// Path to `AsyncAPI` schema file (JSON or YAML)
    schema: PathBuf,
    /// Target language
    #[arg(long, short = 'l')]
    lang: GenerateLanguage,
    /// Output file path
    #[arg(long, short = 'o')]
    output: PathBuf,
}

#[derive(Args, Debug)]
struct AsyncAllArgs {
    /// Path to `AsyncAPI` schema file (JSON or YAML)
    schema: PathBuf,
    /// Output directory (default: current directory)
    #[arg(long, short = 'o', default_value = ".")]
    output: PathBuf,
}

#[derive(Args, Debug)]
struct PhpDtoArgs {
    /// Output directory for generated DTO classes (default: src/Generated)
    #[arg(long, short = 'o', default_value = "src/Generated")]
    output: PathBuf,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum GenerateLanguage {
    #[value(name = "python")]
    Python,
    #[value(name = "typescript")]
    TypeScript,
    #[value(name = "rust")]
    Rust,
    #[value(name = "ruby")]
    Ruby,
    #[value(name = "php")]
    Php,
    #[value(name = "elixir")]
    Elixir,
}

impl From<GenerateLanguage> for codegen::TargetLanguage {
    fn from(lang: GenerateLanguage) -> Self {
        match lang {
            GenerateLanguage::Python => Self::Python,
            GenerateLanguage::TypeScript => Self::TypeScript,
            GenerateLanguage::Rust => Self::Rust,
            GenerateLanguage::Ruby => Self::Ruby,
            GenerateLanguage::Php => Self::Php,
            GenerateLanguage::Elixir => Self::Elixir,
        }
    }
}

fn apply_dto_selection(config: &mut DtoConfig, lang: GenerateLanguage, dto: DtoArg) -> Result<()> {
    match lang {
        GenerateLanguage::Python => match dto {
            DtoArg::Dataclass => config.python = PythonDtoStyle::Dataclass,
            DtoArg::Msgspec => config.python = PythonDtoStyle::Msgspec,
            _ => bail!("DTO '{dto:?}' is not supported for Python"),
        },
        GenerateLanguage::TypeScript => match dto {
            DtoArg::Zod => config.node = NodeDtoStyle::Zod,
            _ => bail!("DTO '{dto:?}' is not supported for TypeScript"),
        },
        GenerateLanguage::Ruby => match dto {
            DtoArg::DrySchema => config.ruby = RubyDtoStyle::DrySchema,
            _ => bail!("DTO '{dto:?}' is not supported for Ruby"),
        },
        GenerateLanguage::Rust => match dto {
            DtoArg::Serde => config.rust = codegen::RustDtoStyle::SerdeStruct,
            _ => bail!("DTO '{dto:?}' is not supported for Rust"),
        },
        GenerateLanguage::Php => match dto {
            DtoArg::ReadonlyClass => config.php = codegen::PhpDtoStyle::ReadonlyClass,
            _ => bail!("DTO '{dto:?}' is not supported for PHP"),
        },
        GenerateLanguage::Elixir => bail!("DTO '{dto:?}' is not supported for Elixir"),
    }
    Ok(())
}

fn default_jsonrpc_output(lang: GenerateLanguage) -> PathBuf {
    let ext = match lang {
        GenerateLanguage::Python => "py",
        GenerateLanguage::TypeScript => "ts",
        GenerateLanguage::Rust => "rs",
        GenerateLanguage::Ruby => "rb",
        GenerateLanguage::Php => "php",
        GenerateLanguage::Elixir => "ex",
    };

    PathBuf::from(format!("handlers.{ext}"))
}

fn default_graphql_output(lang: GenerateLanguage) -> PathBuf {
    let ext = match lang {
        GenerateLanguage::Python => "py",
        GenerateLanguage::TypeScript => "ts",
        GenerateLanguage::Rust => "rs",
        GenerateLanguage::Ruby => "rb",
        GenerateLanguage::Php => "php",
        GenerateLanguage::Elixir => "ex",
    };

    PathBuf::from(format!("generated.{ext}"))
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum DtoArg {
    Dataclass,
    Msgspec,
    Zod,
    DrySchema,
    Serde,
    ReadonlyClass,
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
    match cli.command {
        Commands::Init(args) => init_project(&args),
        #[cfg(feature = "mcp")]
        Commands::Mcp(args) => serve_mcp(&args),
        Commands::Generate { target } => match target {
            GenerateCommand::PhpDto(args) => generate_php_dto(&args),
            GenerateCommand::Sql(args) => generate_sql(args),
            GenerateCommand::Openapi(args) => generate_openapi(args),
            GenerateCommand::Asyncapi(args) => generate_asyncapi(args),
            GenerateCommand::Jsonrpc(args) => generate_jsonrpc(args),
            GenerateCommand::Graphql(args) => generate_graphql(args),
            GenerateCommand::Protobuf(args) => generate_protobuf(args),
        },
        Commands::Testing {
            target: TestingCommand::Asyncapi { target },
        } => match target {
            AsyncapiTestingTarget::Fixtures(args) => generate_asyncapi_fixtures(args),
            AsyncapiTestingTarget::TestApp(args) => generate_asyncapi_test_app(args),
            AsyncapiTestingTarget::All(args) => generate_asyncapi_bundle(args),
        },
        Commands::Doctor(args) => run_doctor(args),
        Commands::Features => {
            print_feature_summary(&app::feature_summary());
            Ok(())
        }
        Commands::ValidateAsyncapi { schema } => {
            print_asyncapi_validation(&app::validate_asyncapi_schema(&schema)?);
            Ok(())
        }
    }
}

fn init_project(args: &InitArgs) -> Result<()> {
    outln!("Creating new Spikard project...");
    outln!("  Project name: {}", args.name);
    outln!("  Language: {:?}", args.lang);
    outln!("  Directory: {}", args.dir.display());
    outln!();

    let request = InitRequest {
        project_name: args.name.clone(),
        language: args.lang.into(),
        project_dir: args.dir.join(&args.name),
        schema_path: None,
    };

    let response = app::init_project(request).context("Failed to create project")?;
    print_init_response(&response);
    Ok(())
}

#[cfg(feature = "mcp")]
fn serve_mcp(args: &McpArgs) -> Result<()> {
    let runtime = tokio::runtime::Runtime::new().context("Failed to create Tokio runtime for MCP server")?;
    match args.transport.to_ascii_lowercase().as_str() {
        "stdio" => runtime
            .block_on(crate::mcp::start_mcp_server())
            .map_err(|error| anyhow::anyhow!(error.to_string()))
            .context("Failed to start MCP server over stdio")?,
        "http" => {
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
        other => bail!("Unknown MCP transport '{other}'. Use 'stdio' or 'http'"),
    }
    Ok(())
}

fn generate_php_dto(args: &PhpDtoArgs) -> Result<()> {
    outln!("Generating PHP DTO classes for Spikard...");
    outln!("  Output directory: {}", args.output.display());
    let assets = app::generate_php_dto(&args.output)?;
    print_codegen_outcome(CodegenOutcome::Files(assets));
    Ok(())
}

fn generate_sql(args: SqlArgs) -> Result<()> {
    if args.lang.is_empty() {
        bail!("At least one --lang is required for `generate sql` (e.g. --lang python --lang typescript)");
    }
    outln!("Generating handlers from annotated SQL...");
    outln!("  Queries: {}", args.queries.display());
    outln!("  Output:  {}", args.output.display());
    let languages: Vec<TargetLanguage> = args.lang.iter().map(|l| (*l).into()).collect();
    let request = CodegenRequest {
        schema_path: args.queries,
        schema_kind: SchemaKind::Sql,
        target: CodegenTargetKind::SqlHandlers {
            schema_paths: args.schema,
            output: args.output,
            dialect: args.dialect.into(),
            languages,
            decimal_mode: args.decimal_mode.into(),
            strict: args.strict,
            emit_openapi: !args.no_openapi,
            api_title: args.api_title,
            api_version: args.api_version,
        },
        dto: None,
    };
    let outcome = app::execute_codegen(request).context("Failed to generate handlers from SQL")?;
    print_codegen_outcome(outcome);
    Ok(())
}

fn generate_openapi(args: OpenapiArgs) -> Result<()> {
    let mut dto_config = DtoConfig::default();
    if let Some(arg) = args.dto {
        apply_dto_selection(&mut dto_config, args.lang, arg)?;
    }
    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language: args.lang.into(),
            output: args.output,
        },
        dto: Some(dto_config),
    };

    let outcome = app::execute_codegen(request).context("Failed to generate code from OpenAPI schema")?;
    print_codegen_outcome(outcome);
    Ok(())
}

fn generate_asyncapi(args: AsyncapiHandlerArgs) -> Result<()> {
    outln!("Generating handler scaffolding from AsyncAPI schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Language: {:?}", args.lang);
    outln!("  Output: {}", args.output.display());
    let mut dto_config = DtoConfig::default();
    if let Some(arg) = args.dto {
        apply_dto_selection(&mut dto_config, args.lang, arg)?;
    }
    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: args.lang.into(),
            output: args.output,
        },
        dto: Some(dto_config),
    };
    print_codegen_outcome(app::execute_codegen(request)?);
    Ok(())
}

fn generate_jsonrpc(args: JsonrpcArgs) -> Result<()> {
    outln!("Generating JSON-RPC 2.0 handlers from OpenRPC schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Language: {:?}", args.lang);
    if let Some(ref path) = args.output {
        outln!("  Output: {}", path.display());
    }
    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::OpenRpc,
        target: CodegenTargetKind::JsonRpcHandlers {
            language: args.lang.into(),
            output: args.output.unwrap_or_else(|| default_jsonrpc_output(args.lang)),
        },
        dto: None,
    };

    let outcome = app::execute_codegen(request).context("Failed to generate code from OpenRPC schema")?;
    print_codegen_outcome(outcome);
    Ok(())
}

fn generate_graphql(args: GraphqlArgs) -> Result<()> {
    outln!("Generating GraphQL code from schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Language: {:?}", args.lang);
    outln!("  Target: {}", args.target);
    if let Some(ref path) = args.output {
        outln!("  Output: {}", path.display());
    }
    let output_path = args.output.unwrap_or_else(|| default_graphql_output(args.lang));

    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::GraphQL,
        target: CodegenTargetKind::GraphQL {
            language: args.lang.into(),
            output: output_path,
            target: args.target,
        },
        dto: None,
    };

    let outcome = app::execute_codegen(request).context("Failed to generate code from GraphQL schema")?;
    print_codegen_outcome(outcome);
    Ok(())
}

fn generate_protobuf(args: ProtobufArgs) -> Result<()> {
    outln!("Generating protobuf code from schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Language: {:?}", args.lang);
    outln!("  Target: {}", args.target);
    outln!("  Output: {}", args.output.display());

    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::Protobuf,
        target: CodegenTargetKind::Protobuf {
            language: args.lang.into(),
            output: args.output,
            target: args.target,
            include_paths: args.include,
        },
        dto: None,
    };

    let outcome = app::execute_codegen(request).context("Failed to generate protobuf code")?;
    print_codegen_outcome(outcome);
    Ok(())
}

fn generate_asyncapi_fixtures(args: AsyncFixtureArgs) -> Result<()> {
    outln!("Generating test fixtures from AsyncAPI schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Output: {}", args.output.display());
    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncFixtures { output: args.output },
        dto: None,
    };
    let files = written_files(app::execute_codegen(request)?)?;
    outln!("\n✓ Generated {} fixture files", files.len());
    Ok(())
}

fn generate_asyncapi_test_app(args: AsyncTestAppArgs) -> Result<()> {
    outln!("Generating test application from AsyncAPI schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Language: {:?}", args.lang);
    outln!("  Output: {}", args.output.display());
    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncTestApp {
            language: args.lang.into(),
            output: args.output,
        },
        dto: None,
    };
    print_codegen_outcome(app::execute_codegen(request)?);
    Ok(())
}

fn generate_asyncapi_bundle(args: AsyncAllArgs) -> Result<()> {
    outln!("Generating all assets from AsyncAPI schema...");
    outln!("  Input: {}", args.schema.display());
    outln!("  Output directory: {}", args.output.display());
    let request = CodegenRequest {
        schema_path: args.schema,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncAll { output: args.output },
        dto: None,
    };
    let files = written_files(app::execute_codegen(request)?)?;
    outln!("\n✓ Generated {} assets:", files.len());
    for asset in files {
        outln!("  - {} -> {}", asset.description, asset.path.display());
    }
    Ok(())
}

fn run_doctor(args: DoctorArgs) -> Result<()> {
    let report = doctor::run(&DoctorRequest {
        project_dir: args.dir,
        languages: args.lang.into_iter().map(Into::into).collect(),
    })?;
    print_doctor_report(&report);

    if report.checks_run() == 0 {
        bail!("No check ran: install the tools listed above, or add the missing configuration");
    }
    if !report.is_healthy() {
        bail!("{} of {} checks failed", report.checks_failed(), report.checks_run());
    }
    Ok(())
}

/// Return the assets of a target that always writes files.
fn written_files(outcome: CodegenOutcome) -> Result<Vec<GeneratedAsset>> {
    match outcome {
        CodegenOutcome::Files(files) => Ok(files),
        CodegenOutcome::InMemory(_) => bail!("The generator returned code instead of writing files"),
    }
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

fn print_codegen_outcome(outcome: CodegenOutcome) {
    match outcome {
        CodegenOutcome::InMemory(code) => outln!("{code}"),
        CodegenOutcome::Files(files) => {
            for asset in files {
                outln!("✓ Generated {} at {}", asset.description, asset.path.display());
            }
        }
    }
}

fn print_feature_summary(summary: &app::FeatureSummary) {
    outln!("Spikard - High-performance HTTP framework\n");
    outln!("Rust Core: {}", if summary.rust_core { "✓" } else { "✗" });
    outln!("\nLanguage Bindings:");
    for binding in &summary.language_bindings {
        outln!("  {}: {}", binding.name, binding.install_hint);
    }
    outln!("\nUsage:");
    for binding in &summary.language_bindings {
        outln!("  {}: {}", binding.name, binding.usage_hint);
    }
    outln!("\nDocumentation: {}", summary.documentation_url);
}

fn print_asyncapi_validation(summary: &app::AsyncApiValidationSummary) {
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
