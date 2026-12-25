//! Code generation operations.

use super::OperationError;
use super::options::{DecimalMode, DtoStyle, GraphqlTarget, Language, ProtobufTarget, SqlDialect};
use crate::codegen::{
    CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, DtoConfig, GeneratedAsset, NodeDtoStyle,
    PhpDtoGenerator, PhpDtoStyle, PythonDtoStyle, RubyDtoStyle, RustDtoStyle, SchemaKind,
};
use anyhow::Context;
use clap::Args;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Generate REST handlers from an `OpenAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateOpenapiRequest {
    /// Path to the `OpenAPI` schema file (JSON or YAML)
    pub schema: PathBuf,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write; without it the code is returned instead (the CLI prints it)
    #[arg(long, short = 'o')]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<PathBuf>,

    /// How models are declared; each value belongs to one language, and without one the language's default applies
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dto: Option<DtoStyle>,
}

/// Generate handler scaffolding from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateAsyncapiHandlersRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: PathBuf,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum)]
    pub language: Language,

    /// File to write
    #[arg(long, short = 'o')]
    pub output: PathBuf,

    /// How models are declared; each value belongs to one language, and without one the language's default applies
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dto: Option<DtoStyle>,
}

/// Generate JSON-RPC 2.0 handlers from an `OpenRPC` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateJsonrpcRequest {
    /// Path to the `OpenRPC` schema file (JSON or YAML)
    pub schema: PathBuf,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write (default: `handlers.<extension of the language>` in the working directory)
    #[arg(long, short = 'o')]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<PathBuf>,
}

/// Generate types, resolvers or the schema from a GraphQL schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateGraphqlRequest {
    /// Path to the GraphQL schema file (.graphql, .gql, or .json for introspection)
    pub schema: PathBuf,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write (default: `generated.<extension of the language>` in the working directory)
    #[arg(long, short = 'o')]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<PathBuf>,

    /// Part of the schema to generate code for; `rbs` exists for Ruby only
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub target: GraphqlTarget,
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
    pub schema: PathBuf,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// File to write
    #[arg(long, short = 'o')]
    pub output: PathBuf,

    /// Part of the schema to generate code for
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub target: ProtobufTarget,

    /// Additional directory used to resolve imported .proto files. Repeat for multiple.
    #[arg(long)]
    #[serde(default)]
    pub include: Vec<PathBuf>,
}

/// Generate the PHP DTO classes (Request and Response) for Spikard integration.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GeneratePhpDtoRequest {
    /// Directory to write the DTO classes to
    #[arg(long, short = 'o', default_value_os_t = default_php_dto_output())]
    #[serde(default = "default_php_dto_output")]
    pub output: PathBuf,
}

/// Generate routes, an `OpenAPI` spec and a language sidecar from annotated SQL queries.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateSqlRequest {
    /// Directory or single file with `.sql` queries annotated with `-- @http <METHOD> <PATH>` etc.
    pub queries: PathBuf,

    /// Path to schema DDL, a file or a directory. Repeat for multiple; at least one is required.
    #[arg(long, required = true)]
    pub schema: Vec<PathBuf>,

    /// SQL dialect of the schema and the queries
    #[arg(long, value_enum, default_value_t)]
    #[serde(default)]
    pub dialect: SqlDialect,

    /// Output directory, created if missing
    #[arg(long, short = 'o', default_value_os_t = default_sql_output())]
    #[serde(default = "default_sql_output")]
    pub output: PathBuf,

    /// Language to write sidecar entries for. Repeat for multiple; at least one is required.
    #[arg(long, value_enum, num_args = 1.., required = true)]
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
}

/// Generate test fixtures from the messages of an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateAsyncapiFixturesRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: PathBuf,

    /// Directory to write the fixtures to
    #[arg(long, short = 'o', default_value_os_t = default_fixtures_output())]
    #[serde(default = "default_fixtures_output")]
    pub output: PathBuf,
}

/// Generate a test application from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateAsyncapiTestAppRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: PathBuf,

    /// Language to generate code for
    #[arg(long = "lang", short = 'l', value_enum)]
    pub language: Language,

    /// File to write
    #[arg(long, short = 'o')]
    pub output: PathBuf,
}

/// Generate the fixtures and the test applications of every language from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerateAsyncapiBundleRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: PathBuf,

    /// Directory to write the fixtures and applications to
    #[arg(long, short = 'o', default_value_os_t = default_bundle_output())]
    #[serde(default = "default_bundle_output")]
    pub output: PathBuf,
}

fn default_php_dto_output() -> PathBuf {
    PathBuf::from("src/Generated")
}

fn default_sql_output() -> PathBuf {
    PathBuf::from("generated")
}

fn default_fixtures_output() -> PathBuf {
    PathBuf::from("testing_data")
}

fn default_bundle_output() -> PathBuf {
    PathBuf::from(".")
}

fn default_api_title() -> String {
    "Generated API".to_string()
}

fn default_api_version() -> String {
    "0.1.0".to_string()
}

fn default_output(stem: &str, language: Language) -> PathBuf {
    PathBuf::from(format!("{stem}.{}", language.file_extension()))
}

/// Generate REST handlers from an `OpenAPI` schema.
///
/// # Errors
///
/// Returns an error if the DTO style does not belong to the language, the schema cannot be parsed or the
/// output cannot be written.
pub fn generate_openapi(request: GenerateOpenapiRequest) -> Result<CodegenOutcome, OperationError> {
    let dto = dto_config(request.language, request.dto)?;
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::Server {
                language: request.language.into(),
                output: request.output,
            },
            dto: Some(dto),
        },
        "Failed to generate code from OpenAPI schema",
    )
}

/// Generate handler scaffolding from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the DTO style does not belong to the language, the schema cannot be parsed or the
/// output cannot be written.
pub fn generate_asyncapi_handlers(request: GenerateAsyncapiHandlersRequest) -> Result<CodegenOutcome, OperationError> {
    let dto = dto_config(request.language, request.dto)?;
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncHandlers {
                language: request.language.into(),
                output: request.output,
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
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_jsonrpc(request: GenerateJsonrpcRequest) -> Result<CodegenOutcome, OperationError> {
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::OpenRpc,
            target: CodegenTargetKind::JsonRpcHandlers {
                language: request.language.into(),
                output: request
                    .output
                    .unwrap_or_else(|| default_output("handlers", request.language)),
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
/// Returns an error if the target does not exist for the language, the schema cannot be parsed or the
/// output cannot be written.
pub fn generate_graphql(request: GenerateGraphqlRequest) -> Result<CodegenOutcome, OperationError> {
    if request.target == GraphqlTarget::Rbs && request.language != Language::Ruby {
        return Err(OperationError::RbsWithoutRuby {
            language: request.language,
        });
    }
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::GraphQL,
            target: CodegenTargetKind::GraphQL {
                language: request.language.into(),
                output: request
                    .output
                    .unwrap_or_else(|| default_output("generated", request.language)),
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
/// Returns an error if the schema or an import cannot be parsed or the output cannot be written.
pub fn generate_protobuf(request: GenerateProtobufRequest) -> Result<CodegenOutcome, OperationError> {
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::Protobuf,
            target: CodegenTargetKind::Protobuf {
                language: request.language.into(),
                output: request.output,
                target: request.target.as_str().to_string(),
                include_paths: request.include,
            },
            dto: None,
        },
        "Failed to generate protobuf code",
    )
}

/// Generate the PHP DTO classes.
///
/// # Errors
///
/// Returns an error if a class cannot be rendered or written.
pub fn generate_php_dto(request: &GeneratePhpDtoRequest) -> Result<CodegenOutcome, OperationError> {
    let classes = PhpDtoGenerator::new()
        .generate_all()
        .context("Failed to generate PHP DTOs")?;

    fs::create_dir_all(&request.output)
        .with_context(|| format!("Failed to create output directory: {}", request.output.display()))?;

    let mut assets = Vec::with_capacity(classes.len());
    for (filename, code) in classes {
        let path = request.output.join(&filename);
        fs::write(&path, code).with_context(|| format!("Failed to write DTO file: {}", path.display()))?;
        assets.push(GeneratedAsset {
            path,
            description: format!("PHP DTO class {filename}"),
        });
    }
    Ok(sorted(CodegenOutcome::Files(assets)))
}

/// Generate routes, an `OpenAPI` spec and a language sidecar from annotated SQL queries.
///
/// # Errors
///
/// Returns an error if no schema or no language is given, the SQL cannot be analysed or the output
/// cannot be written.
pub fn generate_sql(request: GenerateSqlRequest) -> Result<CodegenOutcome, OperationError> {
    if request.schema.is_empty() {
        return Err(OperationError::MissingValue { option: "schema" });
    }
    if request.lang.is_empty() {
        return Err(OperationError::MissingValue { option: "lang" });
    }
    execute(
        CodegenRequest {
            schema_path: request.queries,
            schema_kind: SchemaKind::Sql,
            target: CodegenTargetKind::SqlHandlers {
                schema_paths: request.schema,
                output: request.output,
                dialect: request.dialect.into(),
                languages: request.lang.into_iter().map(Into::into).collect(),
                decimal_mode: request.decimal_mode.into(),
                strict: request.strict,
                emit_openapi: !request.no_openapi,
                api_title: request.api_title,
                api_version: request.api_version,
            },
            dto: None,
        },
        "Failed to generate handlers from SQL",
    )
}

/// Generate test fixtures from the messages of an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_fixtures(request: GenerateAsyncapiFixturesRequest) -> Result<CodegenOutcome, OperationError> {
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncFixtures { output: request.output },
            dto: None,
        },
        "Failed to generate fixtures from AsyncAPI schema",
    )
}

/// Generate a test application from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_test_app(request: GenerateAsyncapiTestAppRequest) -> Result<CodegenOutcome, OperationError> {
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncTestApp {
                language: request.language.into(),
                output: request.output,
            },
            dto: None,
        },
        "Failed to generate a test application from AsyncAPI schema",
    )
}

/// Generate the fixtures and the test applications of every language from an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be parsed or the output cannot be written.
pub fn generate_asyncapi_bundle(request: GenerateAsyncapiBundleRequest) -> Result<CodegenOutcome, OperationError> {
    execute(
        CodegenRequest {
            schema_path: request.schema,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncAll { output: request.output },
            dto: None,
        },
        "Failed to generate assets from AsyncAPI schema",
    )
}

fn execute(request: CodegenRequest, failure: &'static str) -> Result<CodegenOutcome, OperationError> {
    let outcome = CodegenEngine::execute(request).context(failure)?;
    Ok(sorted(outcome))
}

/// Order the written files by path: some generators walk hash maps and report files in random order.
fn sorted(mut outcome: CodegenOutcome) -> CodegenOutcome {
    if let CodegenOutcome::Files(files) = &mut outcome {
        files.sort_by(|left, right| left.path.cmp(&right.path));
    }
    outcome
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
    use clap::ValueEnum;
    use serde_json::json;
    use std::path::Path;
    use tempfile::tempdir;

    fn schema(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing_data/schemas")
            .join(name)
    }

    #[test]
    fn openapi_defaults_to_python_and_returns_the_code() {
        let request: GenerateOpenapiRequest =
            serde_json::from_value(json!({ "schema": schema("todo-api.openapi.yaml") })).expect("minimal request");
        let expected = CodegenEngine::execute(CodegenRequest {
            schema_path: schema("todo-api.openapi.yaml"),
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::Server {
                language: Language::Python.into(),
                output: None,
            },
            dto: Some(DtoConfig::default()),
        })
        .expect("engine generates");

        match (generate_openapi(request).expect("operation generates"), expected) {
            (CodegenOutcome::InMemory(code), CodegenOutcome::InMemory(expected)) => assert_eq!(code, expected),
            other => panic!("expected code instead of files: {other:?}"),
        }
    }

    #[test]
    fn default_outputs_use_the_extension_of_the_language() {
        assert_eq!(default_output("handlers", Language::Python), Path::new("handlers.py"));
        assert_eq!(default_output("handlers", Language::Elixir), Path::new("handlers.ex"));
        assert_eq!(
            default_output("generated", Language::TypeScript),
            Path::new("generated.ts")
        );
    }

    #[test]
    fn every_dto_style_belongs_to_exactly_one_language() {
        for style in DtoStyle::value_variants() {
            let languages = Language::ALL
                .into_iter()
                .filter(|language| dto_config(*language, Some(*style)).is_ok())
                .count();
            assert_eq!(languages, 1, "{style}");
        }
        let error = dto_config(Language::Python, Some(DtoStyle::Zod)).expect_err("zod is not a Python style");
        assert_eq!(error.to_string(), "DTO 'zod' is not supported for Python");
        assert!(error.is_invalid_request());
    }

    #[test]
    fn rbs_target_needs_ruby() {
        let request: GenerateGraphqlRequest =
            serde_json::from_value(json!({ "schema": "schema.graphql", "language": "python", "target": "rbs" }))
                .expect("request");
        let error = generate_graphql(request).expect_err("Python has no RBS signatures");
        assert!(matches!(
            error,
            OperationError::RbsWithoutRuby {
                language: Language::Python
            }
        ));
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
        let output = tempdir().expect("temp dir");
        let outcome = generate_php_dto(&GeneratePhpDtoRequest {
            output: output.path().to_path_buf(),
        })
        .expect("generate");
        let CodegenOutcome::Files(files) = outcome else {
            panic!("expected files");
        };
        let paths: Vec<PathBuf> = files.into_iter().map(|file| file.path).collect();
        assert_eq!(
            paths,
            [output.path().join("Request.php"), output.path().join("Response.php")]
        );
        assert!(paths.iter().all(|path| path.is_file()));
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
            let error = generate_sql(request).expect_err("a value is missing");
            assert_eq!(error.to_string(), format!("at least one `{option}` is required"));
        }
    }

    #[test]
    fn sql_defaults_match_the_documented_ones() {
        let request: GenerateSqlRequest =
            serde_json::from_value(json!({ "queries": "q.sql", "schema": ["s.sql"], "lang": ["python"] }))
                .expect("minimal request");
        assert_eq!(request.output, Path::new("generated"));
        assert_eq!(request.dialect, SqlDialect::PostgreSql);
        assert_eq!(request.decimal_mode, DecimalMode::StringPattern);
        assert_eq!(request.api_title, "Generated API");
        assert_eq!(request.api_version, "0.1.0");
        assert!(!request.strict);
        assert!(!request.no_openapi);
    }
}
