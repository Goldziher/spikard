//! Code generation operations.

use super::error::OperationError;
use super::locate::{SpecLocation, locate};
use super::options::{DecimalMode, DtoStyle, GraphqlTarget, Language, ProtobufTarget, SpecInput, SqlDialect};
use super::plan::{self, GenerationResult, WriteOptions, input};
use super::project_file::{ProjectFile, Target};
use crate::codegen::{
    Artifacts, CodegenEngine, CodegenRequest, CodegenTargetKind, DtoConfig, NodeDtoStyle, PhpDtoStyle, PythonDtoStyle,
    Rendered, RenderedFile, RubyDtoStyle, RustDtoStyle, SchemaKind,
};
use crate::workspace::{ProjectPath, Workspace};
use anyhow::{Context, anyhow};
use clap::Args;
use serde::{Deserialize, Serialize};
use spikard_codegen::CodegenError;
use spikard_codegen::frontend::Diagnostic;
use std::path::PathBuf;

/// Directory that `generate` writes to if neither the request nor `spikard.toml` names one.
const DEFAULT_OUT: &str = "generated";

/// Options that every `generate` command shares, each with one meaning.
#[derive(Debug, Clone, Default, Args, Serialize, Deserialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateOptions {
    /// Language to generate code for. Required unless `generate.lang` in spikard.toml names one
    #[arg(long = "lang", short = 'l', value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,

    /// Directory to write to, created if missing. Without one, `generate.out` in spikard.toml applies, else
    /// `generated`
    #[arg(long, value_name = "DIRECTORY")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "mcp", schemars(example = &"src/generated"))]
    pub out: Option<ProjectPath>,

    /// Deprecated predecessor of `--out`. It names the file itself where a command writes one file
    #[arg(long, short = 'o', hide = true, conflicts_with = "out")]
    #[serde(skip)]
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

/// Generate everything that `spikard.toml` lists.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct GenerateProjectRequest {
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

impl GenerateProjectRequest {
    /// Whether any option is set.
    pub(crate) const fn has_options(&self) -> bool {
        self.dry_run || self.check || self.diff || self.force
    }
}

/// Generate REST handlers from an `OpenAPI` schema.
///
/// The output is a directory with the models, the routes and a file for your handlers. Later runs replace the
/// models and the routes, and keep the handlers.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateOpenapiRequest {
    /// Path to the `OpenAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/openapi.yaml"))]
    pub schema: ProjectPath,

    /// How models are declared; each value belongs to one language, and without one the language's default applies
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dto: Option<DtoStyle>,

    /// Fail if the schema has a construct that the code does not carry, instead of returning a warning
    #[arg(long)]
    #[serde(default)]
    pub strict: bool,

    /// Return the models, the routes and the handlers as one text instead of writing them to files; the CLI
    /// prints it. Not together with a directory
    #[arg(long, conflicts_with_all = ["out", "output"])]
    #[serde(default)]
    pub stdout: bool,

    #[command(flatten)]
    #[serde(flatten)]
    pub options: GenerateOptions,
}

/// Generate WebSocket and SSE handlers from an `AsyncAPI` schema, for Rust, Python, TypeScript or Ruby.
///
/// The output is a directory with the models, the routes, a file for your handlers and a test of every
/// channel. Later runs keep the handlers.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateAsyncapiHandlersRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/asyncapi.yaml"))]
    pub schema: ProjectPath,

    /// How models are declared; each value belongs to one language, and without one the language's default applies
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dto: Option<DtoStyle>,

    #[command(flatten)]
    #[serde(flatten)]
    pub options: GenerateOptions,
}

/// Generate JSON-RPC 2.0 handlers from an `OpenRPC` schema.
///
/// The output is a directory with the models, the dispatcher and a file for your handlers. Later runs keep
/// the handlers.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateJsonrpcRequest {
    /// Path to the `OpenRPC` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/openrpc.json"))]
    pub schema: ProjectPath,

    #[command(flatten)]
    #[serde(flatten)]
    pub options: GenerateOptions,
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
pub struct GenerateGraphqlRequest {
    /// Path to the GraphQL schema file (.graphql, .gql, or .json for introspection)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/schema.graphql"))]
    pub schema: ProjectPath,

    /// Part of the schema to generate code for; `rbs` exists for Ruby only
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub target: GraphqlTarget,

    /// Return the code instead of writing it to a file; the CLI prints it. Not together with a directory
    #[arg(long, conflicts_with_all = ["out", "output"])]
    #[serde(default)]
    pub stdout: bool,

    #[command(flatten)]
    #[serde(flatten)]
    pub options: GenerateOptions,
}

/// Generate messages and gRPC services from a Protobuf schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateProtobufRequest {
    /// Path to the .proto schema file
    #[cfg_attr(feature = "mcp", schemars(example = &"proto/service.proto"))]
    pub schema: ProjectPath,

    /// Part of the schema to generate code for
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub target: ProtobufTarget,

    /// Additional directory used to resolve imported .proto files. Repeat for multiple.
    #[arg(long)]
    #[serde(default)]
    #[cfg_attr(feature = "mcp", schemars(example = ["proto/include"]))]
    pub include: Vec<ProjectPath>,

    /// Return the code instead of writing it to a file; the CLI prints it. Not together with a directory
    #[arg(long, conflicts_with_all = ["out", "output"])]
    #[serde(default)]
    pub stdout: bool,

    #[command(flatten)]
    #[serde(flatten)]
    pub options: GenerateOptions,
}

/// Preview: write routes, an `OpenAPI` spec and a language sidecar for annotated SQL queries, as JSON.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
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

    #[command(flatten)]
    #[serde(flatten)]
    pub options: GenerateOptions,
}

pub(super) fn default_api_title() -> String {
    "Generated API".to_string()
}

pub(super) fn default_api_version() -> String {
    "0.1.0".to_string()
}

/// Generate everything that `spikard.toml` lists. One plan covers all of it, so a conflict in one target
/// stops the run before the first write of any.
///
/// # Errors
///
/// Returns an error if there is no `spikard.toml`, if it is not valid or lists nothing, if a schema cannot
/// be turned into code, if the output cannot be written or, with `check`, if it is not up to date.
pub fn generate_project(
    workspace: &Workspace,
    request: &GenerateProjectRequest,
) -> Result<GenerationResult, OperationError> {
    let options = WriteOptions::new(request.dry_run, request.force).comparing(request.check, request.diff)?;
    let project = ProjectFile::load(workspace)?.ok_or_else(|| OperationError::NoProjectFile {
        root: workspace.root().to_path_buf(),
    })?;
    let (mut files, mut warnings) = (Vec::new(), Vec::new());
    for target in project.targets(workspace)? {
        let (rendered, diagnostics) = into_files(render_target(workspace, &target)?)?;
        files.extend(rendered);
        let schema = target.schema();
        warnings.extend(diagnostics.iter().map(|diagnostic| format!("'{schema}': {diagnostic}")));
    }
    let mut result = plan::generate(workspace, files, options)?;
    result.warnings.extend(warnings);
    Ok(result)
}

fn render_target(workspace: &Workspace, target: &Target) -> Result<Rendered, OperationError> {
    match target {
        Target::Openapi(request) => render_openapi(workspace, request),
        Target::Asyncapi(request) => render_asyncapi_handlers(workspace, request),
        Target::Jsonrpc(request) => render_jsonrpc(workspace, request),
        Target::Graphql(request) => render_graphql(workspace, request),
        Target::Protobuf(request) => render_protobuf(workspace, request),
        Target::Sql(request) => render_sql(workspace, request),
    }
}

/// A schema of any kind, with the inputs that only some kinds have.
#[derive(Debug, Clone)]
pub(super) struct SpecSource {
    /// The schema; for SQL, the queries
    pub(super) schema: ProjectPath,
    /// Schema DDL for SQL
    pub(super) tables: Vec<ProjectPath>,
    /// SQL dialect of the queries and the DDL
    pub(super) dialect: SqlDialect,
    /// Directories with imported .proto files
    pub(super) include: Vec<ProjectPath>,
}

impl SpecSource {
    /// A schema that is one file.
    pub(super) fn of(schema: ProjectPath) -> Self {
        Self {
            schema,
            tables: Vec::new(),
            dialect: SqlDialect::default(),
            include: Vec::new(),
        }
    }
}

/// Render everything that `spikard generate` writes for a schema of `kind` with default options, and report
/// what the schema contains and the files do not.
pub(super) fn render_spec(
    workspace: &Workspace,
    kind: SpecInput,
    source: &SpecSource,
    language: Language,
    out: &ProjectPath,
) -> Result<(Vec<RenderedFile>, Vec<Diagnostic>), OperationError> {
    let schema = source.schema.clone();
    let options = GenerateOptions {
        language: Some(language),
        out: Some(out.clone()),
        ..GenerateOptions::default()
    };
    let (dto, stdout) = (None, false);
    let target = match kind {
        SpecInput::Openapi => Target::Openapi(GenerateOpenapiRequest {
            schema,
            dto,
            strict: false,
            stdout,
            options,
        }),
        SpecInput::Asyncapi => Target::Asyncapi(GenerateAsyncapiHandlersRequest { schema, dto, options }),
        SpecInput::Openrpc => Target::Jsonrpc(GenerateJsonrpcRequest { schema, options }),
        SpecInput::Graphql => Target::Graphql(GenerateGraphqlRequest {
            schema,
            target: GraphqlTarget::default(),
            stdout,
            options,
        }),
        SpecInput::Protobuf => Target::Protobuf(GenerateProtobufRequest {
            schema,
            target: ProtobufTarget::default(),
            include: source.include.clone(),
            stdout,
            options,
        }),
        SpecInput::Sql => Target::Sql(GenerateSqlRequest {
            queries: schema,
            schema: source.tables.clone(),
            dialect: source.dialect,
            decimal_mode: DecimalMode::default(),
            strict: false,
            no_openapi: false,
            api_title: default_api_title(),
            api_version: default_api_version(),
            options,
        }),
    };
    into_files(render_target(workspace, &target)?)
}

/// Generate REST handlers from an `OpenAPI` schema.
///
/// # Errors
///
/// Returns an error if no language is given, the DTO style does not belong to it, the schema cannot be
/// parsed or the output cannot be written. With `strict`, also if the code does not carry a construct of the
/// schema.
pub fn generate_openapi(
    workspace: &Workspace,
    request: &GenerateOpenapiRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render_openapi(workspace, request)?;
    finish(workspace, rendered, request.stdout, &request.options)
}

fn render_openapi(workspace: &Workspace, request: &GenerateOpenapiRequest) -> Result<Rendered, OperationError> {
    const FAILURE: &str = "Failed to generate code from OpenAPI schema";

    let language = language(workspace, &request.options)?;
    let dto = dto_config(language, request.dto)?;
    // Without a directory, the generator returns the code as one text.
    let output = if request.stdout {
        None
    } else {
        Some(destination(workspace, &request.options)?.directory())
    };
    let codegen = CodegenRequest {
        schema_path: input(workspace, &request.schema)?,
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language: language.into(),
            output,
        },
        dto: Some(dto),
    };
    let rendered = render(workspace, &codegen, FAILURE)?;
    if request.strict
        && let Some(first) = rendered.diagnostics.first()
    {
        let location = SpecLocation::at_pointer(&codegen.schema_path, first.pointer.clone());
        let unsupported = CodegenError::UnsupportedConstructs(rendered.diagnostics);
        return Err(OperationError::InvalidInput {
            location,
            error: anyhow::Error::new(unsupported).context(FAILURE),
        });
    }
    Ok(rendered)
}

/// Generate WebSocket and SSE handlers from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if no language is given, it has no `AsyncAPI` generator, the DTO style does not belong
/// to it, the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_handlers(
    workspace: &Workspace,
    request: &GenerateAsyncapiHandlersRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render_asyncapi_handlers(workspace, request)?;
    finish(workspace, rendered, false, &request.options)
}

fn render_asyncapi_handlers(
    workspace: &Workspace,
    request: &GenerateAsyncapiHandlersRequest,
) -> Result<Rendered, OperationError> {
    let language = language(workspace, &request.options)?;
    if !SpecInput::Asyncapi.languages().contains(&language) {
        return Err(OperationError::UnsupportedAsyncapiLanguage { language });
    }
    let dto = dto_config(language, request.dto)?;
    render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncHandlers {
                language: language.into(),
                output: destination(workspace, &request.options)?.directory(),
            },
            dto: Some(dto),
        },
        "Failed to generate handlers from AsyncAPI schema",
    )
}

/// Generate JSON-RPC 2.0 handlers from an `OpenRPC` schema.
///
/// # Errors
///
/// Returns an error if no language is given, the schema cannot be parsed or the output cannot be written.
pub fn generate_jsonrpc(
    workspace: &Workspace,
    request: &GenerateJsonrpcRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render_jsonrpc(workspace, request)?;
    finish(workspace, rendered, false, &request.options)
}

fn render_jsonrpc(workspace: &Workspace, request: &GenerateJsonrpcRequest) -> Result<Rendered, OperationError> {
    let language = language(workspace, &request.options)?;
    render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::OpenRpc,
            target: CodegenTargetKind::JsonRpcHandlers {
                language: language.into(),
                output: destination(workspace, &request.options)?.directory(),
            },
            dto: None,
        },
        "Failed to generate code from OpenRPC schema",
    )
}

/// Generate types, resolvers or the schema from a GraphQL schema.
///
/// # Errors
///
/// Returns an error if no language is given, the target does not exist for it, the schema cannot be parsed
/// or the output cannot be written.
pub fn generate_graphql(
    workspace: &Workspace,
    request: &GenerateGraphqlRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render_graphql(workspace, request)?;
    finish(workspace, rendered, request.stdout, &request.options)
}

fn render_graphql(workspace: &Workspace, request: &GenerateGraphqlRequest) -> Result<Rendered, OperationError> {
    let language = language(workspace, &request.options)?;
    check_graphql_target(language, request.target)?;
    let extension = if request.target == GraphqlTarget::Rbs {
        "rbs"
    } else {
        language.file_extension()
    };
    // The files of a split output import each other by these names.
    let stem = match request.target {
        GraphqlTarget::Types => "types",
        GraphqlTarget::Resolvers => "resolvers",
        GraphqlTarget::Schema => "schema",
        GraphqlTarget::All | GraphqlTarget::Rbs => "graphql_schema",
    };
    render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::GraphQL,
            target: CodegenTargetKind::GraphQL {
                language: language.into(),
                output: destination(workspace, &request.options)?.file(stem, extension),
                target: request.target.as_str().to_string(),
            },
            dto: None,
        },
        "Failed to generate code from GraphQL schema",
    )
}

/// Generate messages and gRPC services from a Protobuf schema.
///
/// # Errors
///
/// Returns an error if no language is given, an include directory does not exist, the schema or an import
/// cannot be parsed or the output cannot be written.
pub fn generate_protobuf(
    workspace: &Workspace,
    request: &GenerateProtobufRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render_protobuf(workspace, request)?;
    finish(workspace, rendered, request.stdout, &request.options)
}

fn render_protobuf(workspace: &Workspace, request: &GenerateProtobufRequest) -> Result<Rendered, OperationError> {
    let language = language(workspace, &request.options)?;
    render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::Protobuf,
            target: CodegenTargetKind::Protobuf {
                language: language.into(),
                output: output_file(workspace, &request.options, "protobuf_services", language)?,
                target: request.target.as_str().to_string(),
                include_paths: inputs(workspace, &request.include)?,
            },
            dto: None,
        },
        "Failed to generate protobuf code",
    )
}

/// Write routes, an `OpenAPI` spec and a language sidecar for annotated SQL queries.
///
/// # Errors
///
/// Returns an error if no schema or no language is given, the SQL cannot be analysed or the output
/// cannot be written.
pub fn generate_sql(workspace: &Workspace, request: &GenerateSqlRequest) -> Result<GenerationResult, OperationError> {
    let rendered = render_sql(workspace, request)?;
    finish(workspace, rendered, false, &request.options)
}

fn render_sql(workspace: &Workspace, request: &GenerateSqlRequest) -> Result<Rendered, OperationError> {
    if request.schema.is_empty() {
        return Err(OperationError::MissingValue { option: "schema" });
    }
    let language = language(workspace, &request.options)?;
    render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.queries)?,
            schema_kind: SchemaKind::Sql,
            target: CodegenTargetKind::SqlHandlers {
                schema_paths: inputs(workspace, &request.schema)?,
                output: destination(workspace, &request.options)?.directory(),
                dialect: request.dialect.into(),
                languages: vec![language.into()],
                decimal_mode: request.decimal_mode.into(),
                strict: request.strict,
                emit_openapi: !request.no_openapi,
                api_title: request.api_title.clone(),
                api_version: request.api_version.clone(),
            },
            dto: None,
        },
        "Failed to generate handlers from SQL",
    )
}

impl GenerateOptions {
    const fn write(&self) -> Result<WriteOptions, OperationError> {
        WriteOptions::new(self.dry_run, self.force).comparing(self.check, self.diff)
    }
}

/// Where a command writes.
enum Destination {
    /// Directory that the command names its files in
    Directory(PathBuf),
    /// Path of the deprecated `--output`: the file of a command that writes one, else the directory
    Exact(PathBuf),
}

impl Destination {
    fn file(self, stem: &str, extension: &str) -> PathBuf {
        match self {
            Self::Directory(directory) => directory.join(format!("{stem}.{extension}")),
            Self::Exact(path) => path,
        }
    }

    fn directory(self) -> PathBuf {
        match self {
            Self::Directory(path) | Self::Exact(path) => path,
        }
    }
}

fn destination(workspace: &Workspace, options: &GenerateOptions) -> Result<Destination, OperationError> {
    if let Some(output) = &options.output {
        warn_about_output();
        return Ok(Destination::Exact(workspace.resolve(output)?));
    }
    let out = match &options.out {
        Some(out) => Some(out.clone()),
        None => ProjectFile::load(workspace)?.and_then(|project| project.out().cloned()),
    };
    let out = out.unwrap_or_else(|| DEFAULT_OUT.into());
    Ok(Destination::Directory(workspace.resolve(&out)?))
}

fn output_file(
    workspace: &Workspace,
    options: &GenerateOptions,
    stem: &str,
    language: Language,
) -> Result<PathBuf, OperationError> {
    Ok(destination(workspace, options)?.file(stem, language.file_extension()))
}

fn warn_about_output() {
    tracing::warn!(
        "`--output` and `-o` are deprecated and go away after this minor release: use `--out`, which names a directory"
    );
}

fn language(workspace: &Workspace, options: &GenerateOptions) -> Result<Language, OperationError> {
    let language = match options.language {
        Some(language) => Some(language),
        None => ProjectFile::load(workspace)?.and_then(|project| project.language()),
    };
    language.ok_or(OperationError::MissingLanguage)
}

/// Render the files of `request`. This reads the schema and writes nothing, so every failure is about the
/// input.
pub(super) fn render(
    workspace: &Workspace,
    request: &CodegenRequest,
    failure: &'static str,
) -> Result<Rendered, OperationError> {
    CodegenEngine::render(request, Some(workspace))
        .context(failure)
        .map_err(|error| OperationError::InvalidInput {
            location: locate(workspace, request, &error),
            error,
        })
}

/// The files of a rendering that has a destination, and what they leave out.
pub(super) fn into_files(rendered: Rendered) -> Result<(Vec<RenderedFile>, Vec<Diagnostic>), OperationError> {
    match rendered.artifacts {
        Artifacts::Files(files) => Ok((files, rendered.diagnostics)),
        Artifacts::Inline(_) => Err(OperationError::Failed(anyhow!(
            "the generator returned code without a file name"
        ))),
    }
}

/// Write what a command rendered or, for `stdout`, return the code.
fn finish(
    workspace: &Workspace,
    rendered: Rendered,
    stdout: bool,
    options: &GenerateOptions,
) -> Result<GenerationResult, OperationError> {
    let write = options.write()?;
    let warnings: Vec<String> = rendered.diagnostics.iter().map(ToString::to_string).collect();
    let mut result = if stdout {
        if write.compares() {
            return Err(OperationError::ExclusiveOptions {
                first: "stdout",
                second: if options.check { "check" } else { "diff" },
            });
        }
        inline(rendered.artifacts, options)?
    } else {
        let (files, _) = into_files(rendered)?;
        plan::generate(workspace, files, write)?
    };
    result.warnings.extend(warnings);
    Ok(result)
}

/// The code of a rendering that is one text or one file.
fn inline(artifacts: Artifacts, options: &GenerateOptions) -> Result<GenerationResult, OperationError> {
    if options.out.is_some() || options.output.is_some() {
        return Err(OperationError::StdoutAndDirectory);
    }
    let code = match artifacts {
        Artifacts::Inline(code) => code,
        Artifacts::Files(files) => {
            let [file] = <[RenderedFile; 1]>::try_from(files)
                .map_err(|files| OperationError::StdoutNeedsOneFile { files: files.len() })?;
            file.content
        }
    };
    Ok(GenerationResult {
        dry_run: options.dry_run,
        files: Vec::new(),
        inline_code: Some(code),
        up_to_date: None,
        diff: None,
        warnings: Vec::new(),
    })
}

fn inputs(workspace: &Workspace, paths: &[ProjectPath]) -> Result<Vec<PathBuf>, OperationError> {
    paths.iter().map(|path| input(workspace, path)).collect()
}

/// Check that `target` exists for `language`.
pub(super) fn check_graphql_target(language: Language, target: GraphqlTarget) -> Result<(), OperationError> {
    if target == GraphqlTarget::Rbs && language != Language::Ruby {
        return Err(OperationError::RbsWithoutRuby { language });
    }
    Ok(())
}

pub(super) fn dto_config(language: Language, dto: Option<DtoStyle>) -> Result<DtoConfig, OperationError> {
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
    use crate::operations::{ErrorCode, FileAction};
    use clap::ValueEnum;
    use serde_json::json;
    use std::path::Path;
    use tempfile::{TempDir, tempdir};

    fn schemas() -> Workspace {
        Workspace::at(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas")).expect("schemas")
    }

    /// A project with a small GraphQL schema.
    fn graphql_project() -> (TempDir, Workspace) {
        let directory = tempdir().expect("temp dir");
        std::fs::write(
            directory.path().join("schema.graphql"),
            "type Query {\n  hello: String!\n}\n",
        )
        .expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");
        (directory, workspace)
    }

    fn graphql(options: &serde_json::Value) -> GenerateGraphqlRequest {
        let mut request = json!({ "schema": "schema.graphql" });
        let fields = request.as_object_mut().expect("an object");
        fields.extend(options.as_object().expect("an object").clone());
        serde_json::from_value(request).expect("request")
    }

    fn paths(result: GenerationResult) -> Vec<PathBuf> {
        result.files.into_iter().map(|file| file.path).collect()
    }

    #[test]
    fn stdout_returns_the_content_of_the_file() {
        let (_directory, workspace) = graphql_project();
        let written = generate_graphql(&workspace, &graphql(&json!({ "language": "python", "out": "code" })))
            .expect("write the file");
        let returned = generate_graphql(&workspace, &graphql(&json!({ "language": "python", "stdout": true })))
            .expect("return the code");

        assert!(returned.files.is_empty());
        let path = workspace.root().join("code/graphql_schema.py");
        assert_eq!(paths(written), std::slice::from_ref(&path));
        assert_eq!(
            returned.inline_code,
            Some(std::fs::read_to_string(path).expect("read the file"))
        );
        assert!(!workspace.root().join(DEFAULT_OUT).exists());
    }

    #[test]
    fn stdout_needs_one_file_and_no_directory() {
        let (_directory, workspace) = graphql_project();
        let error = generate_graphql(&workspace, &graphql(&json!({ "language": "ruby", "stdout": true })))
            .expect_err("the code and its signatures");
        assert!(
            matches!(error, OperationError::StdoutNeedsOneFile { files: 2 }),
            "{error}"
        );

        let request = graphql(&json!({ "language": "python", "stdout": true, "out": "code" }));
        let error = generate_graphql(&workspace, &request).expect_err("a directory as well");
        assert!(matches!(error, OperationError::StdoutAndDirectory), "{error}");
        assert_eq!(error.code(), ErrorCode::UsageError);
    }

    #[test]
    fn the_language_and_the_directory_come_from_the_project_file() {
        let (_directory, workspace) = graphql_project();
        let error = generate_graphql(&workspace, &graphql(&json!({}))).expect_err("no language");
        assert!(matches!(error, OperationError::MissingLanguage), "{error}");

        let root = workspace.root();
        let default = generate_graphql(&workspace, &graphql(&json!({ "language": "php" }))).expect("generate");
        assert_eq!(paths(default), [root.join("generated/graphql_schema.php")]);

        std::fs::write(
            root.join("spikard.toml"),
            "[generate]\nlang = \"elixir\"\nout = \"lib\"\n",
        )
        .expect("write project file");
        let configured = generate_graphql(&workspace, &graphql(&json!({}))).expect("generate");
        assert_eq!(paths(configured), [root.join("lib/graphql_schema.ex")]);
        let overridden =
            generate_graphql(&workspace, &graphql(&json!({ "language": "rust", "out": "src" }))).expect("generate");
        assert_eq!(paths(overridden), [root.join("src/graphql_schema.rs")]);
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
        let (_directory, workspace) = graphql_project();
        let request = |output: &str| {
            let mut request = graphql(&json!({ "language": "ruby" }));
            request.options.output = Some(output.into());
            request
        };

        let error = generate_graphql(&workspace, &request("api.rbs")).expect_err("one path for two files");
        assert!(matches!(error, OperationError::DuplicateOutput { .. }), "{error}");
        assert_eq!(error.code(), ErrorCode::UsageError);
        assert!(!workspace.root().join("api.rbs").exists());

        let result = generate_graphql(&workspace, &request("api.rb")).expect("two files");
        assert_eq!(result.files.len(), 2);
    }

    #[test]
    fn signatures_have_their_own_extension() {
        let (_directory, workspace) = graphql_project();
        let result = generate_graphql(&workspace, &graphql(&json!({ "language": "ruby", "target": "rbs" })))
            .expect("signatures");
        assert_eq!(paths(result), [workspace.root().join("generated/graphql_schema.rbs")]);
    }

    #[test]
    fn each_target_has_its_own_file_name() {
        let (_directory, workspace) = graphql_project();
        for (target, file) in [
            ("types", "types.py"),
            ("resolvers", "resolvers.py"),
            ("schema", "schema.py"),
            ("all", "graphql_schema.py"),
        ] {
            let request = graphql(&json!({ "language": "python", "target": target }));
            let result = generate_graphql(&workspace, &request).expect("generate");
            assert_eq!(
                paths(result),
                [workspace.root().join("generated").join(file)],
                "{target}"
            );
        }
    }

    #[test]
    fn a_preview_language_has_no_asyncapi_handlers() {
        for (language, name) in [("php", "PHP"), ("elixir", "Elixir")] {
            let request = serde_json::from_value(json!({
                "schema": "chat-service.asyncapi.yaml", "language": language, "out": "events", "dry_run": true
            }))
            .expect("request");
            let error = generate_asyncapi_handlers(&schemas(), &request).expect_err("no generator");
            assert_eq!(error.code(), ErrorCode::UsageError);
            assert!(error.to_string().ends_with(name), "{error}");
        }
    }

    #[test]
    fn a_schema_error_names_the_failure_once() {
        let directory = tempdir().expect("temp dir");
        std::fs::write(directory.path().join("schema.graphql"), "type Query {").expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");
        let request =
            serde_json::from_value(json!({ "schema": "schema.graphql", "language": "python" })).expect("request");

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
            json!({ "schema": "schema.graphql", "output": "api.rb" }),
        ] {
            assert!(
                serde_json::from_value::<GenerateGraphqlRequest>(request.clone()).is_err(),
                "{request}"
            );
        }
    }

    #[test]
    fn a_dry_run_reports_the_plan_and_writes_nothing() {
        let (directory, workspace) = graphql_project();

        let request = graphql(&json!({ "language": "ruby", "out": "code", "dry_run": true }));
        let plan = generate_graphql(&workspace, &request).expect("plan");

        assert!(plan.dry_run);
        assert!(plan.files.iter().all(|file| file.action == FileAction::Create));
        assert_eq!(plan.files.len(), 2);
        assert!(!directory.path().join("code").exists());
    }

    #[test]
    fn every_command_compares_its_files_with_those_on_disk() {
        let (_directory, workspace) = graphql_project();
        std::fs::write(
            workspace.root().join("spikard.toml"),
            "[generate]\nlang = \"python\"\n\n[[generate.graphql]]\nschema = \"schema.graphql\"\n",
        )
        .expect("write project file");
        let project = |options: serde_json::Value| {
            let request: GenerateProjectRequest = serde_json::from_value(options).expect("request");
            generate_project(&workspace, &request)
        };
        for check in [
            project(json!({ "check": true })),
            generate_graphql(&workspace, &graphql(&json!({ "check": true }))),
        ] {
            let error = check.expect_err("nothing is generated yet");
            assert_eq!(error.code(), ErrorCode::StaleOutput);
        }
        assert!(!workspace.root().join(DEFAULT_OUT).exists());

        project(json!({})).expect("generate");
        for check in [
            project(json!({ "check": true })),
            generate_graphql(&workspace, &graphql(&json!({ "check": true }))),
        ] {
            assert_eq!(check.expect("up to date").up_to_date, Some(true));
        }
        let diff = project(json!({ "diff": true })).expect("diff").diff;
        assert_eq!(diff.as_deref(), Some(""));
    }

    #[test]
    fn a_comparison_needs_files() {
        let (_directory, workspace) = graphql_project();
        for option in ["check", "diff"] {
            let mut request = json!({ "language": "python", "stdout": true });
            request[option] = json!(true);
            let error = generate_graphql(&workspace, &graphql(&request)).expect_err("no files to compare");
            assert_eq!(error.to_string(), format!("`stdout` and `{option}` cannot be combined"));
            assert_eq!(error.code(), ErrorCode::UsageError);
        }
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
            let request = serde_json::from_value(json!({ "schema": schema, "language": "python" })).expect("request");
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
        let request = serde_json::from_value(json!({ "schema": "api.proto", "language": "python", "out": "code" }))
            .expect("request");

        let error = generate_protobuf(&workspace, &request).expect_err("the import leaves the root");

        assert_eq!(error.code(), ErrorCode::PathOutsideRoot);
        assert!(!root.join("code").exists());
    }

    /// The compiler would report the import that it does not find, and not the misspelled directory.
    #[test]
    fn a_missing_include_directory_is_an_error() {
        let directory = tempdir().expect("temp dir");
        std::fs::write(
            directory.path().join("api.proto"),
            "syntax = \"proto3\";\nmessage Note {\n  string id = 1;\n}\n",
        )
        .expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");
        let request =
            serde_json::from_value(json!({ "schema": "api.proto", "language": "python", "include": ["prto"] }))
                .expect("request");

        let error = generate_protobuf(&workspace, &request).expect_err("the directory is missing");

        assert_eq!(error.code(), ErrorCode::InputNotFound);
        assert!(error.to_string().contains("prto"), "{error}");
        assert!(!directory.path().join("generated").exists());
    }

    #[test]
    fn sql_needs_a_schema_and_a_language() {
        let error = |request: serde_json::Value| {
            let request: GenerateSqlRequest = serde_json::from_value(request).expect("request");
            generate_sql(&schemas(), &request).expect_err("a value is missing")
        };
        let no_schema = error(json!({ "queries": "q.sql", "schema": [], "language": "python" }));
        assert_eq!(no_schema.to_string(), "at least one `schema` is required");
        let no_language = error(json!({ "queries": "q.sql", "schema": ["s.sql"] }));
        assert!(matches!(no_language, OperationError::MissingLanguage), "{no_language}");
    }

    #[test]
    fn sql_defaults_match_the_documented_ones() {
        let request: GenerateSqlRequest =
            serde_json::from_value(json!({ "queries": "q.sql", "schema": ["s.sql"] })).expect("minimal request");
        assert_eq!(request.options.out, None);
        assert_eq!(request.dialect, SqlDialect::PostgreSql);
        assert_eq!(request.decimal_mode, DecimalMode::StringPattern);
        assert_eq!(request.api_title, "Generated API");
        assert_eq!(request.api_version, "0.1.0");
        assert!(!request.strict);
        assert!(!request.no_openapi);
    }
}
