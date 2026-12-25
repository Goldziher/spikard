//! Code generation operations.

use super::error::OperationError;
use super::options::{DecimalMode, DtoStyle, GraphqlTarget, Language, ProtobufTarget, SqlDialect};
use super::plan::{self, GenerationResult, WriteOptions, input};
use crate::codegen::{
    Artifacts, CodegenEngine, CodegenRequest, CodegenTargetKind, DtoConfig, NodeDtoStyle, PhpDtoGenerator, PhpDtoStyle,
    PythonDtoStyle, Rendered, RenderedFile, RubyDtoStyle, RustDtoStyle, SchemaKind,
};
use crate::workspace::{ProjectPath, Workspace};
use anyhow::Context;
use clap::Args;
use serde::{Deserialize, Serialize};
use spikard_codegen::CodegenError;
use std::path::PathBuf;

/// Generate REST handlers from an `OpenAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateOpenapiRequest {
    /// Path to the `OpenAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/openapi.yaml"))]
    pub schema: ProjectPath,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// Directory to write the models, the routes and a file for your handlers to. Later runs keep the
    /// handlers. Without it the code is returned as one text instead (the CLI prints it)
    #[arg(long, short = 'o')]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "mcp", schemars(example = &"src/api"))]
    pub output: Option<ProjectPath>,

    /// How models are declared; each value belongs to one language, and without one the language's default applies
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dto: Option<DtoStyle>,

    /// Fail if the schema has a construct that the code does not carry, instead of returning a warning
    #[arg(long)]
    #[serde(default)]
    pub strict: bool,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate handler scaffolding from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateAsyncapiHandlersRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/asyncapi.yaml"))]
    pub schema: ProjectPath,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum)]
    pub language: Language,

    /// File to write
    #[arg(long, short = 'o')]
    #[cfg_attr(feature = "mcp", schemars(example = &"src/events.py"))]
    pub output: ProjectPath,

    /// How models are declared; each value belongs to one language, and without one the language's default applies
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dto: Option<DtoStyle>,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate JSON-RPC 2.0 handlers from an `OpenRPC` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateJsonrpcRequest {
    /// Path to the `OpenRPC` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/openrpc.json"))]
    pub schema: ProjectPath,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write (default: `handlers.<extension of the language>` in the project root)
    #[arg(long, short = 'o')]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "mcp", schemars(example = &"src/rpc.py"))]
    pub output: Option<ProjectPath>,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate types, resolvers or the schema from a GraphQL schema.
///
/// The generator is a preview outside the stability policy: its output can change in any release.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateGraphqlRequest {
    /// Path to the GraphQL schema file (.graphql, .gql, or .json for introspection)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/schema.graphql"))]
    pub schema: ProjectPath,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write (default: `generated.<extension of the language>` in the project root)
    #[arg(long, short = 'o')]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "mcp", schemars(example = &"src/graphql.py"))]
    pub output: Option<ProjectPath>,

    /// Part of the schema to generate code for; `rbs` exists for Ruby only
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub target: GraphqlTarget,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate messages and gRPC services from a Protobuf schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateProtobufRequest {
    /// Path to the .proto schema file
    #[cfg_attr(feature = "mcp", schemars(example = &"proto/service.proto"))]
    pub schema: ProjectPath,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write
    #[arg(long, short = 'o')]
    #[cfg_attr(feature = "mcp", schemars(example = &"src/service.py"))]
    pub output: ProjectPath,

    /// Part of the schema to generate code for
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub target: ProtobufTarget,

    /// Additional directory used to resolve imported .proto files. Repeat for multiple.
    #[arg(long)]
    #[serde(default)]
    #[cfg_attr(feature = "mcp", schemars(example = ["proto/include"]))]
    pub include: Vec<ProjectPath>,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate the PHP DTO classes (Request and Response) for Spikard integration.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GeneratePhpDtoRequest {
    /// Directory to write the DTO classes to
    #[arg(long, short = 'o', default_value_os_t = default_php_dto_output())]
    #[serde(default = "default_php_dto_output")]
    pub output: ProjectPath,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate routes, an `OpenAPI` spec and a language sidecar from annotated SQL queries.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateSqlRequest {
    /// Directory or single file with `.sql` queries annotated with `-- @http <METHOD> <PATH>` etc.
    #[cfg_attr(feature = "mcp", schemars(example = &"sql/queries"))]
    pub queries: ProjectPath,

    /// Path to schema DDL, a file or a directory. Repeat for multiple; at least one is required.
    #[arg(long, required = true)]
    #[cfg_attr(feature = "mcp", schemars(example = ["sql/schema.sql"]))]
    pub schema: Vec<ProjectPath>,

    /// SQL dialect of the schema and the queries
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub dialect: SqlDialect,

    /// Output directory, created if missing
    #[arg(long, short = 'o', default_value_os_t = default_sql_output())]
    #[serde(default = "default_sql_output")]
    pub output: ProjectPath,

    /// Language to write sidecar entries for. Repeat for multiple; at least one is required.
    #[arg(long, value_enum, num_args = 1.., required = true)]
    #[cfg_attr(feature = "mcp", schemars(example = ["python", "typescript"]))]
    pub lang: Vec<Language>,

    /// How decimals appear in JSON: `string-pattern` is lossless, `number` is lossy
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub decimal_mode: DecimalMode,

    /// Fail on unrecognised neutral types instead of falling back to any JSON
    #[arg(long)]
    #[serde(default)]
    pub strict: bool,

    /// Do not write the `OpenAPI` 3.1 spec
    #[arg(long)]
    #[serde(default)]
    pub no_openapi: bool,

    /// API title in the `OpenAPI` spec
    #[arg(long, default_value_t = default_api_title())]
    #[serde(default = "default_api_title")]
    pub api_title: String,

    /// API version in the `OpenAPI` spec
    #[arg(long, default_value_t = default_api_version())]
    #[serde(default = "default_api_version")]
    pub api_version: String,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate test fixtures from the messages of an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateAsyncapiFixturesRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/asyncapi.yaml"))]
    pub schema: ProjectPath,

    /// Directory to write the fixtures to
    #[arg(long, short = 'o', default_value_os_t = default_fixtures_output())]
    #[serde(default = "default_fixtures_output")]
    pub output: ProjectPath,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate a test application from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateAsyncapiTestAppRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/asyncapi.yaml"))]
    pub schema: ProjectPath,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum)]
    pub language: Language,

    /// File to write
    #[arg(long, short = 'o')]
    #[cfg_attr(feature = "mcp", schemars(example = &"tests/app.py"))]
    pub output: ProjectPath,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Generate the fixtures and the test applications of every language from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateAsyncapiBundleRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/asyncapi.yaml"))]
    pub schema: ProjectPath,

    /// Directory to write the fixtures and applications to
    #[arg(long, short = 'o', default_value_os_t = default_bundle_output())]
    #[serde(default = "default_bundle_output")]
    pub output: ProjectPath,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Compare the generated files with the schema and write nothing. Fails with `stale_output`, exit code 4,
    /// if a run would change a file.
    #[arg(long)]
    #[serde(default)]
    pub check: bool,

    /// Return what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    #[serde(default)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate, and handler skeletons that exist
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

fn default_php_dto_output() -> ProjectPath {
    ProjectPath::from("src/Generated")
}

fn default_sql_output() -> ProjectPath {
    ProjectPath::from("generated")
}

fn default_fixtures_output() -> ProjectPath {
    ProjectPath::from("testing_data")
}

fn default_bundle_output() -> ProjectPath {
    ProjectPath::from(".")
}

fn default_api_title() -> String {
    "Generated API".to_string()
}

fn default_api_version() -> String {
    "0.1.0".to_string()
}

fn default_output(stem: &str, language: Language) -> ProjectPath {
    ProjectPath::from(format!("{stem}.{}", language.file_extension()).as_str())
}

/// Generate REST handlers from an `OpenAPI` schema.
///
/// # Errors
///
/// Returns an error if the DTO style does not belong to the language, the schema cannot be parsed or the
/// output cannot be written. With `strict`, also if the code does not carry a construct of the schema.
pub fn generate_openapi(
    workspace: &Workspace,
    request: &GenerateOpenapiRequest,
) -> Result<GenerationResult, OperationError> {
    const FAILURE: &str = "Failed to generate code from OpenAPI schema";

    let dto = dto_config(request.language, request.dto)?;
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let strict = request.strict;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language: request.language.into(),
            output: request
                .output
                .as_ref()
                .map(|output| workspace.resolve(output))
                .transpose()?,
        },
        dto: Some(dto),
    };
    let mut rendered = render(workspace, &request, FAILURE)?;
    if strict && !rendered.diagnostics.is_empty() {
        let unsupported = CodegenError::UnsupportedConstructs(std::mem::take(&mut rendered.diagnostics));
        return Err(OperationError::InvalidInput {
            path: request.schema_path,
            error: anyhow::Error::new(unsupported).context(FAILURE),
        });
    }
    finish(workspace, rendered, options)
}

/// Generate handler scaffolding from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the DTO style does not belong to the language, the schema cannot be parsed or the
/// output cannot be written.
pub fn generate_asyncapi_handlers(
    workspace: &Workspace,
    request: &GenerateAsyncapiHandlersRequest,
) -> Result<GenerationResult, OperationError> {
    let dto = dto_config(request.language, request.dto)?;
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncHandlers {
            language: request.language.into(),
            output: workspace.resolve(&request.output)?,
        },
        dto: Some(dto),
    };
    generate(
        workspace,
        &request,
        "Failed to generate handlers from AsyncAPI schema",
        options,
    )
}

/// Generate JSON-RPC 2.0 handlers from an `OpenRPC` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_jsonrpc(
    workspace: &Workspace,
    request: &GenerateJsonrpcRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::OpenRpc,
        target: CodegenTargetKind::JsonRpcHandlers {
            language: request.language.into(),
            output: output_or_default(workspace, request.output.as_ref(), "handlers", request.language)?,
        },
        dto: None,
    };
    generate(
        workspace,
        &request,
        "Failed to generate code from OpenRPC schema",
        options,
    )
}

/// Generate types, resolvers or the schema from a GraphQL schema.
///
/// # Errors
///
/// Returns an error if the target does not exist for the language, the schema cannot be parsed or the
/// output cannot be written.
pub fn generate_graphql(
    workspace: &Workspace,
    request: &GenerateGraphqlRequest,
) -> Result<GenerationResult, OperationError> {
    if request.target == GraphqlTarget::Rbs && request.language != Language::Ruby {
        return Err(OperationError::RbsWithoutRuby {
            language: request.language,
        });
    }
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::GraphQL,
        target: CodegenTargetKind::GraphQL {
            language: request.language.into(),
            output: output_or_default(workspace, request.output.as_ref(), "generated", request.language)?,
            target: request.target.as_str().to_string(),
        },
        dto: None,
    };
    generate(
        workspace,
        &request,
        "Failed to generate code from GraphQL schema",
        options,
    )
}

/// Generate messages and gRPC services from a Protobuf schema.
///
/// # Errors
///
/// Returns an error if the schema or an import cannot be parsed or the output cannot be written.
pub fn generate_protobuf(
    workspace: &Workspace,
    request: &GenerateProtobufRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::Protobuf,
        target: CodegenTargetKind::Protobuf {
            language: request.language.into(),
            output: workspace.resolve(&request.output)?,
            target: request.target.as_str().to_string(),
            include_paths: resolve_all(workspace, &request.include)?,
        },
        dto: None,
    };
    generate(workspace, &request, "Failed to generate protobuf code", options)
}

/// Generate the PHP DTO classes.
///
/// # Errors
///
/// Returns an error if a class cannot be rendered or written.
pub fn generate_php_dto(
    workspace: &Workspace,
    request: &GeneratePhpDtoRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let output = workspace.resolve(&request.output)?;
    let files = PhpDtoGenerator::new()
        .generate_all()
        .context("Failed to generate PHP DTOs")?
        .into_iter()
        .map(|(filename, code)| {
            let description = format!("PHP DTO class {filename}");
            RenderedFile::generated(output.join(filename), description, Language::Php.into(), &code)
        })
        .collect();
    plan::generate(workspace, files, options)
}

/// Generate routes, an `OpenAPI` spec and a language sidecar from annotated SQL queries.
///
/// # Errors
///
/// Returns an error if no schema or no language is given, the SQL cannot be analysed or the output
/// cannot be written.
pub fn generate_sql(workspace: &Workspace, request: &GenerateSqlRequest) -> Result<GenerationResult, OperationError> {
    if request.schema.is_empty() {
        return Err(OperationError::MissingValue { option: "schema" });
    }
    if request.lang.is_empty() {
        return Err(OperationError::MissingValue { option: "lang" });
    }
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.queries)?,
        schema_kind: SchemaKind::Sql,
        target: CodegenTargetKind::SqlHandlers {
            schema_paths: inputs(workspace, &request.schema)?,
            output: workspace.resolve(&request.output)?,
            dialect: request.dialect.into(),
            languages: request.lang.iter().copied().map(Into::into).collect(),
            decimal_mode: request.decimal_mode.into(),
            strict: request.strict,
            emit_openapi: !request.no_openapi,
            api_title: request.api_title.clone(),
            api_version: request.api_version.clone(),
        },
        dto: None,
    };
    generate(workspace, &request, "Failed to generate handlers from SQL", options)
}

/// Generate test fixtures from the messages of an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_fixtures(
    workspace: &Workspace,
    request: &GenerateAsyncapiFixturesRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncFixtures {
            output: workspace.resolve(&request.output)?,
        },
        dto: None,
    };
    generate(
        workspace,
        &request,
        "Failed to generate fixtures from AsyncAPI schema",
        options,
    )
}

/// Generate a test application from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_test_app(
    workspace: &Workspace,
    request: &GenerateAsyncapiTestAppRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncTestApp {
            language: request.language.into(),
            output: workspace.resolve(&request.output)?,
        },
        dto: None,
    };
    generate(
        workspace,
        &request,
        "Failed to generate a test application from AsyncAPI schema",
        options,
    )
}

/// Generate the fixtures and the test applications of every language from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_bundle(
    workspace: &Workspace,
    request: &GenerateAsyncapiBundleRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let request = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::AsyncApi,
        target: CodegenTargetKind::AsyncAll {
            output: workspace.resolve(&request.output)?,
        },
        dto: None,
    };
    generate(
        workspace,
        &request,
        "Failed to generate assets from AsyncAPI schema",
        options,
    )
}

/// Render the files of `request` and carry out or report the plan to write them.
fn generate(
    workspace: &Workspace,
    request: &CodegenRequest,
    failure: &'static str,
    options: WriteOptions,
) -> Result<GenerationResult, OperationError> {
    finish(workspace, render(workspace, request, failure)?, options)
}

fn render(workspace: &Workspace, request: &CodegenRequest, failure: &'static str) -> Result<Rendered, OperationError> {
    // Rendering reads the schema and writes nothing, so every failure is about the input.
    CodegenEngine::render(request, Some(workspace))
        .context(failure)
        .map_err(|error| OperationError::InvalidInput {
            path: request.schema_path.clone(),
            error,
        })
}

fn finish(
    workspace: &Workspace,
    rendered: Rendered,
    options: WriteOptions,
) -> Result<GenerationResult, OperationError> {
    let mut result = match rendered.artifacts {
        Artifacts::Inline(_) if options.compares() => return Err(OperationError::MissingValue { option: "output" }),
        Artifacts::Inline(code) => GenerationResult {
            dry_run: !options.writes(),
            files: Vec::new(),
            inline_code: Some(code),
            up_to_date: None,
            diff: None,
            warnings: Vec::new(),
        },
        Artifacts::Files(files) => plan::generate(workspace, files, options)?,
    };
    result
        .warnings
        .extend(rendered.diagnostics.iter().map(ToString::to_string));
    Ok(result)
}

fn output_or_default(
    workspace: &Workspace,
    output: Option<&ProjectPath>,
    stem: &str,
    language: Language,
) -> Result<PathBuf, OperationError> {
    let resolved = match output {
        Some(output) => workspace.resolve(output),
        None => workspace.resolve(&default_output(stem, language)),
    };
    Ok(resolved?)
}

fn inputs(workspace: &Workspace, paths: &[ProjectPath]) -> Result<Vec<PathBuf>, OperationError> {
    paths.iter().map(|path| input(workspace, path)).collect()
}

fn resolve_all(workspace: &Workspace, paths: &[ProjectPath]) -> Result<Vec<PathBuf>, OperationError> {
    paths.iter().map(|path| Ok(workspace.resolve(path)?)).collect()
}

fn dto_config(language: Language, dto: Option<DtoStyle>) -> Result<DtoConfig, OperationError> {
    let mut config = DtoConfig::default();
    let Some(dto) = dto else {
        return Ok(config);
    };
    match (language, dto) {
        (Language::Python, DtoStyle::Dataclass) => config.python = PythonDtoStyle::Dataclass,
        (Language::Python, DtoStyle::Msgspec) => config.python = PythonDtoStyle::Msgspec,
        (Language::TypeScript, DtoStyle::Zod) => config.node = NodeDtoStyle::Zod,
        (Language::Ruby, DtoStyle::DrySchema) => config.ruby = RubyDtoStyle::DrySchema,
        (Language::Rust, DtoStyle::Serde) => config.rust = RustDtoStyle::SerdeStruct,
        (Language::Php, DtoStyle::ReadonlyClass) => config.php = PhpDtoStyle::ReadonlyClass,
        _ => return Err(OperationError::UnsupportedDto { dto, language }),
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::CodegenOutcome;
    use crate::operations::{ErrorCode, FileAction};
    use clap::ValueEnum;
    use serde_json::json;
    use std::path::Path;
    use tempfile::tempdir;

    fn schemas() -> Workspace {
        Workspace::at(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas")).expect("schemas")
    }

    fn php_dto(workspace: &Workspace, options: serde_json::Value) -> Result<GenerationResult, OperationError> {
        let request = serde_json::from_value(options).expect("request");
        generate_php_dto(workspace, &request)
    }

    #[test]
    fn openapi_defaults_to_python_and_returns_the_code() {
        let request: GenerateOpenapiRequest =
            serde_json::from_value(json!({ "schema": "todo-api.openapi.yaml" })).expect("minimal request");
        let expected = CodegenEngine::execute(CodegenRequest {
            schema_path: schemas().root().join("todo-api.openapi.yaml"),
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::Server {
                language: Language::Python.into(),
                output: None,
            },
            dto: Some(DtoConfig::default()),
        })
        .expect("engine generates");

        let result = generate_openapi(&schemas(), &request).expect("operation generates");
        assert!(result.files.is_empty());
        match expected {
            CodegenOutcome::InMemory(expected) => assert_eq!(result.inline_code, Some(expected)),
            CodegenOutcome::Files(files) => panic!("expected code instead of files: {files:?}"),
        }
    }

    #[test]
    fn default_outputs_use_the_extension_of_the_language() {
        assert_eq!(default_output("handlers", Language::Python), "handlers.py".into());
        assert_eq!(default_output("handlers", Language::Elixir), "handlers.ex".into());
        assert_eq!(default_output("generated", Language::TypeScript), "generated.ts".into());
    }

    #[test]
    fn every_dto_style_belongs_to_exactly_one_language() {
        for style in DtoStyle::value_variants() {
            let accepting = |language: &Language| dto_config(*language, Some(*style)).is_ok();
            let languages: Vec<Language> = Language::ALL.into_iter().filter(accepting).collect();
            assert_eq!(languages.len(), 1, "{style}");
            for language in Language::ALL {
                assert_eq!(
                    language.dto_styles().contains(style),
                    languages.contains(&language),
                    "{language}: {style}"
                );
            }
        }
        let error = dto_config(Language::Python, Some(DtoStyle::Zod)).expect_err("zod is not a Python style");
        assert_eq!(error.to_string(), "DTO 'zod' is not supported for Python");
        assert_eq!(error.code(), ErrorCode::UsageError);
    }

    #[test]
    fn rbs_target_needs_ruby() {
        let request: GenerateGraphqlRequest =
            serde_json::from_value(json!({ "schema": "schema.graphql", "language": "python", "target": "rbs" }))
                .expect("request");
        let error = generate_graphql(&schemas(), &request).expect_err("Python has no RBS signatures");
        assert!(matches!(
            error,
            OperationError::RbsWithoutRuby {
                language: Language::Python
            }
        ));
    }

    #[test]
    fn the_signatures_of_ruby_do_not_replace_the_code() {
        let directory = tempdir().expect("temp dir");
        std::fs::write(
            directory.path().join("schema.graphql"),
            "type Query {\n  hello: String!\n}\n",
        )
        .expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");
        let request = |output: &str| -> GenerateGraphqlRequest {
            serde_json::from_value(json!({ "schema": "schema.graphql", "language": "ruby", "output": output }))
                .expect("request")
        };

        let error = generate_graphql(&workspace, &request("api.rbs")).expect_err("one path for two files");
        assert!(matches!(error, OperationError::DuplicateOutput { .. }), "{error}");
        assert_eq!(error.code(), ErrorCode::UsageError);
        assert!(!directory.path().join("api.rbs").exists());

        let result = generate_graphql(&workspace, &request("api.rb")).expect("two files");
        assert_eq!(result.files.len(), 2);
    }

    #[test]
    fn a_schema_error_names_the_failure_once() {
        let directory = tempdir().expect("temp dir");
        std::fs::write(directory.path().join("schema.graphql"), "type Query {").expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");
        let request = serde_json::from_value(json!({ "schema": "schema.graphql" })).expect("request");

        let report = generate_graphql(&workspace, &request)
            .expect_err("not a GraphQL schema")
            .report();

        assert!(!report.causes.is_empty());
        assert!(!report.causes.contains(&report.message), "{report:?}");
    }

    #[test]
    fn unknown_values_and_fields_are_rejected() {
        for request in [
            json!({ "schema": "schema.graphql", "target": "nope" }),
            json!({ "schema": "schema.graphql", "language": "cobol" }),
            json!({ "schema": "schema.graphql", "lang": "ruby" }),
        ] {
            assert!(
                serde_json::from_value::<GenerateGraphqlRequest>(request.clone()).is_err(),
                "{request}"
            );
        }
    }

    #[test]
    fn php_dto_files_are_reported_in_order() {
        let directory = tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");
        let result = php_dto(&workspace, json!({ "output": "dto" })).expect("generate");
        let paths: Vec<PathBuf> = result.files.into_iter().map(|file| file.path).collect();
        assert_eq!(
            paths,
            [
                workspace.root().join("dto/Request.php"),
                workspace.root().join("dto/Response.php")
            ]
        );
        assert!(paths.iter().all(|path| path.is_file()));
    }

    #[test]
    fn a_dry_run_reports_the_plan_and_writes_nothing() {
        let directory = tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");

        let plan = php_dto(&workspace, json!({ "output": "dto", "dry_run": true })).expect("plan");

        assert!(plan.dry_run);
        assert!(plan.files.iter().all(|file| file.action == FileAction::Create));
        assert_eq!(plan.files.len(), 2);
        assert!(!directory.path().join("dto").exists());
    }

    #[test]
    fn a_missing_schema_and_an_unreadable_one_are_told_apart() {
        let directory = tempdir().expect("temp dir");
        std::fs::write(directory.path().join("broken.json"), "{ \"openapi\": ").expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");

        for (schema, code) in [
            ("missing.json", ErrorCode::InputNotFound),
            ("broken.json", ErrorCode::InvalidInput),
            ("../schema.json", ErrorCode::PathOutsideRoot),
        ] {
            let request = serde_json::from_value(json!({ "schema": schema })).expect("request");
            let error = generate_openapi(&workspace, &request).expect_err(schema);
            assert_eq!(error.code(), code, "{schema}");
        }
    }

    #[test]
    fn an_import_outside_the_root_is_refused() {
        let directory = tempdir().expect("temp dir");
        let root = directory.path().join("root");
        std::fs::create_dir(&root).expect("create root");
        std::fs::write(
            directory.path().join("secret.proto"),
            "syntax = \"proto3\";\nmessage Secret {\n  string id = 1;\n}\n",
        )
        .expect("write import");
        std::fs::write(
            root.join("api.proto"),
            "syntax = \"proto3\";\nimport \"../secret.proto\";\nmessage Note {\n  string id = 1;\n}\n",
        )
        .expect("write schema");
        let workspace = Workspace::at(&root).expect("root");
        let request = serde_json::from_value(json!({ "schema": "api.proto", "output": "api.py" })).expect("request");

        let error = generate_protobuf(&workspace, &request).expect_err("the import leaves the root");

        assert_eq!(error.code(), ErrorCode::PathOutsideRoot);
        assert!(!root.join("api.py").exists());
    }

    #[test]
    fn sql_needs_a_schema_and_a_language() {
        for (request, option) in [
            (
                json!({ "queries": "q.sql", "schema": [], "lang": ["python"] }),
                "schema",
            ),
            (json!({ "queries": "q.sql", "schema": ["s.sql"], "lang": [] }), "lang"),
        ] {
            let request: GenerateSqlRequest = serde_json::from_value(request).expect("request");
            let error = generate_sql(&schemas(), &request).expect_err("a value is missing");
            assert_eq!(error.to_string(), format!("at least one `{option}` is required"));
        }
    }

    #[test]
    fn sql_defaults_match_the_documented_ones() {
        let request: GenerateSqlRequest =
            serde_json::from_value(json!({ "queries": "q.sql", "schema": ["s.sql"], "lang": ["python"] }))
                .expect("minimal request");
        assert_eq!(request.output, "generated".into());
        assert_eq!(request.dialect, SqlDialect::PostgreSql);
        assert_eq!(request.decimal_mode, DecimalMode::StringPattern);
        assert_eq!(request.api_title, "Generated API");
        assert_eq!(request.api_version, "0.1.0");
        assert!(!request.strict);
        assert!(!request.no_openapi);
    }
}
