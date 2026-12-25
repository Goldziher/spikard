use super::asyncapi::render_fixtures;
use super::asyncapi::{Protocol, parse_asyncapi_schema};
use super::asyncapi::{
    generate_elixir_handler_app, generate_elixir_test_app, generate_nodejs_handler_app, generate_nodejs_test_app,
    generate_php_handler_app, generate_php_test_app, generate_python_handler_app, generate_python_test_app,
    generate_ruby_handler_app, generate_ruby_test_app, generate_rust_handler_app, generate_rust_test_app,
};
use super::graphql::generators::GraphQLGenerator;
use super::graphql::generators::elixir::ElixirGenerator;
use super::graphql::generators::php::PhpGenerator;
use super::graphql::generators::python::PythonGenerator;
use super::graphql::generators::ruby::RubyGenerator;
use super::graphql::generators::typescript::TypeScriptGenerator;
use super::graphql::{RustGenerator, parse_graphql_schema};
use super::openrpc::{
    generate_elixir_handler_app as generate_openrpc_elixir_handler,
    generate_php_handler_app as generate_openrpc_php_handler,
    generate_python_handler_app as generate_openrpc_python_handler,
    generate_ruby_handler_app as generate_openrpc_ruby_handler,
    generate_rust_handler_app as generate_openrpc_rust_handler,
    generate_typescript_handler_app as generate_openrpc_typescript_handler, parse_openrpc_schema,
};
use super::rendered::RenderedFile;
use super::sql::{SqlCodegenConfig, render_sql};
use super::{DtoConfig, TargetLanguage, detect_primary_protocol, generate_from_openapi, generate_project_from_openapi};
use crate::workspace::Workspace;
use anyhow::{Context, Result, bail};
use asyncapiv3::spec::AsyncApiV3Spec;
use heck::ToKebabCase;
use scythe_core::dialect::SqlDialect;
use spikard_codegen::backend::{Owner, ProjectFile};
use spikard_codegen::frontend::Diagnostic;
use spikard_codegen::paths::output_path;
use spikard_codegen::sql::DecimalMode;
use std::path::{Path, PathBuf};

/// Code generation schema families supported by the CLI
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaKind {
    OpenApi,
    AsyncApi,
    OpenRpc,
    GraphQL,
    Protobuf,
    /// Annotated SQL queries (consumed via scythe + the `spikard_codegen::sql` module)
    Sql,
}

/// Type of artifact to generate for a schema
#[derive(Clone)]
pub enum CodegenTargetKind {
    /// Generate server code for a language (`OpenAPI` today)
    Server {
        language: TargetLanguage,
        /// Directory for the files. Without it the code is one source text.
        output: Option<PathBuf>,
    },
    /// Generate `AsyncAPI` fixtures (SSE/WebSocket)
    AsyncFixtures { output: PathBuf },
    /// Generate `AsyncAPI` test application for a language
    AsyncTestApp { language: TargetLanguage, output: PathBuf },
    /// Generate `AsyncAPI` handler scaffolding for a language
    AsyncHandlers { language: TargetLanguage, output: PathBuf },
    /// Generate fixtures + test applications for all `AsyncAPI` languages
    AsyncAll { output: PathBuf },
    /// Generate JSON-RPC handler scaffolding for a language
    JsonRpcHandlers { language: TargetLanguage, output: PathBuf },
    /// Generate GraphQL types, resolvers, or schema for a language
    GraphQL {
        language: TargetLanguage,
        output: PathBuf,
        target: String,
    },
    /// Generate Protobuf messages and gRPC services
    Protobuf {
        language: TargetLanguage,
        output: PathBuf,
        target: String,
        include_paths: Vec<PathBuf>,
    },
    /// Generate routes + OpenAPI + sidecar from annotated SQL queries
    SqlHandlers {
        schema_paths: Vec<PathBuf>,
        output: PathBuf,
        dialect: SqlDialect,
        languages: Vec<TargetLanguage>,
        decimal_mode: DecimalMode,
        strict: bool,
        emit_openapi: bool,
        api_title: String,
        api_version: String,
    },
}

/// Request executed by the code generation engine
#[derive(Debug, Clone)]
pub struct CodegenRequest {
    pub schema_path: PathBuf,
    pub schema_kind: SchemaKind,
    pub target: CodegenTargetKind,
    pub dto: Option<DtoConfig>,
}

/// Represents an asset emitted by the code generation engine
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GeneratedAsset {
    pub path: PathBuf,
    pub description: String,
}

/// Output of the engine run
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum CodegenOutcome {
    /// Generated code that should be printed to stdout (no file requested)
    InMemory(String),
    /// Files that were written to disk
    Files(Vec<GeneratedAsset>),
}

/// Output of the generators before anything is written
#[derive(Debug, Clone)]
pub struct Rendered {
    pub artifacts: Artifacts,
    /// What the schema contains and the artifacts do not. Only the `OpenAPI` generators report it.
    pub diagnostics: Vec<Diagnostic>,
}

impl Rendered {
    const fn files(files: Vec<RenderedFile>) -> Self {
        Self {
            artifacts: Artifacts::Files(files),
            diagnostics: Vec::new(),
        }
    }
}

/// What the generators rendered
#[derive(Debug, Clone)]
pub enum Artifacts {
    /// Generated code that no file was requested for
    Inline(String),
    /// Files to write
    Files(Vec<RenderedFile>),
}

/// Code generation runtime orchestrating schema parsing and artifact generation
pub struct CodegenEngine;

impl CodegenEngine {
    /// Render the requested artifacts and write them, whatever is at their paths.
    ///
    /// The operations of the CLI and the MCP server do not use this: they check the rendered files
    /// against the project first.
    ///
    /// # Errors
    ///
    /// Returns an error if rendering fails or an output file cannot be written.
    #[allow(clippy::needless_pass_by_value, reason = "a request is made for one run")]
    pub fn execute(request: CodegenRequest) -> Result<CodegenOutcome> {
        let rendered = Self::render(&request, None)?;
        for diagnostic in &rendered.diagnostics {
            tracing::warn!(schema = %request.schema_path.display(), %diagnostic, "schema is not fully supported");
        }
        match rendered.artifacts {
            Artifacts::Inline(code) => Ok(CodegenOutcome::InMemory(code)),
            Artifacts::Files(files) => files
                .into_iter()
                .map(RenderedFile::write)
                .collect::<Result<_>>()
                .map(CodegenOutcome::Files),
        }
    }

    /// Render the requested artifacts without writing anything. The header of every generated file
    /// names the schema.
    ///
    /// This parses the schema and renders the code. It never starts an external process:
    /// `spikard doctor` runs the language toolchains. With a workspace, files that a schema refers
    /// to are refused if they are outside its root.
    ///
    /// # Errors
    ///
    /// Returns an error if the schema cannot be read or parsed, or if the schema kind does not
    /// support the requested target.
    pub fn render(request: &CodegenRequest, workspace: Option<&Workspace>) -> Result<Rendered> {
        let mut rendered = Self::render_target(request, workspace)?;
        if let Artifacts::Files(files) = &mut rendered.artifacts {
            let spec = spec_name(&request.schema_path, workspace);
            for file in files {
                file.name_spec(&spec);
            }
        }
        Ok(rendered)
    }

    #[allow(clippy::too_many_lines, reason = "one flat sequence of cases")]
    fn render_target(request: &CodegenRequest, workspace: Option<&Workspace>) -> Result<Rendered> {
        match (&request.schema_kind, &request.target) {
            (SchemaKind::OpenApi, CodegenTargetKind::Server { language, output }) => {
                let dto = request.dto.clone().unwrap_or_default();
                let Some(directory) = output else {
                    let generated = generate_from_openapi(&request.schema_path, *language, &dto)?;
                    return Ok(Rendered {
                        artifacts: Artifacts::Inline(generated.code),
                        diagnostics: generated.diagnostics,
                    });
                };
                let project = generate_project_from_openapi(&request.schema_path, *language, &dto)?;
                let files = project
                    .files
                    .iter()
                    .map(|file| server_file(directory, *language, file))
                    .collect();
                Ok(Rendered {
                    artifacts: Artifacts::Files(files),
                    diagnostics: project.diagnostics,
                })
            }
            (SchemaKind::AsyncApi, CodegenTargetKind::AsyncFixtures { output }) => {
                let spec = parse_asyncapi_schema(&request.schema_path)
                    .context("Failed to parse AsyncAPI schema for fixture generation")?;
                let protocol = detect_primary_protocol(&spec)?;
                Ok(Rendered::files(render_fixtures(&spec, output, protocol)?))
            }
            (SchemaKind::AsyncApi, CodegenTargetKind::AsyncTestApp { language, output }) => {
                let spec = parse_asyncapi_schema(&request.schema_path)
                    .context("Failed to parse AsyncAPI schema for test app generation")?;
                let protocol = detect_primary_protocol(&spec)?;
                let asset = Self::generate_asyncapi_app(&spec, protocol, *language, output)?;
                Ok(Rendered::files(vec![asset]))
            }
            (SchemaKind::AsyncApi, CodegenTargetKind::AsyncHandlers { language, output }) => {
                let spec = parse_asyncapi_schema(&request.schema_path)
                    .context("Failed to parse AsyncAPI schema for handler generation")?;
                let protocol = detect_primary_protocol(&spec)?;
                let asset = Self::generate_asyncapi_handler(&spec, protocol, *language, output)?;
                Ok(Rendered::files(vec![asset]))
            }
            (SchemaKind::AsyncApi, CodegenTargetKind::AsyncAll { output }) => {
                let spec = parse_asyncapi_schema(&request.schema_path)
                    .context("Failed to parse AsyncAPI schema for all-assets generation")?;
                let protocol = detect_primary_protocol(&spec)?;
                let assets = Self::generate_asyncapi_bundle(&spec, protocol, output)?;
                Ok(Rendered::files(assets))
            }
            (SchemaKind::OpenRpc, CodegenTargetKind::JsonRpcHandlers { language, output }) => {
                let spec = parse_openrpc_schema(&request.schema_path)
                    .context("Failed to parse OpenRPC schema for handler generation")?;
                let asset = Self::generate_openrpc_handler(&spec, *language, output)?;
                Ok(Rendered::files(vec![asset]))
            }
            (
                SchemaKind::GraphQL,
                CodegenTargetKind::GraphQL {
                    language,
                    output,
                    target,
                },
            ) => {
                let assets = Self::generate_graphql_code(&request.schema_path, *language, output, target)?;
                Ok(Rendered::files(assets))
            }
            (
                SchemaKind::Protobuf,
                CodegenTargetKind::Protobuf {
                    language,
                    output,
                    target,
                    include_paths,
                },
            ) => {
                let schema =
                    super::protobuf::parse_proto_schema_in_workspace(&request.schema_path, include_paths, workspace)?;

                let proto_target = match target.as_str() {
                    "all" => super::protobuf::generators::ProtobufTarget::All,
                    "messages" => super::protobuf::generators::ProtobufTarget::Messages,
                    "services" => super::protobuf::generators::ProtobufTarget::Services,
                    _ => bail!("Invalid protobuf target: {target}. Use 'all', 'messages', or 'services'"),
                };

                let code = match language {
                    TargetLanguage::Python => super::protobuf::generate_python_protobuf(&schema, &proto_target)?,
                    TargetLanguage::TypeScript => {
                        super::protobuf::generate_typescript_protobuf(&schema, &proto_target)?
                    }
                    TargetLanguage::Ruby => super::protobuf::generate_ruby_protobuf(&schema, &proto_target)?,
                    TargetLanguage::Php => super::protobuf::generate_php_protobuf(&schema, &proto_target)?,
                    TargetLanguage::Rust => super::protobuf::generate_rust_protobuf(&schema, &proto_target)?,
                    TargetLanguage::Elixir => super::protobuf::generate_elixir_protobuf(&schema, &proto_target)?,
                };

                Ok(Rendered::files(vec![RenderedFile::generated(
                    output.clone(),
                    format!("{} Protobuf code", language_name(*language)),
                    *language,
                    &code,
                )]))
            }
            (
                SchemaKind::Sql,
                CodegenTargetKind::SqlHandlers {
                    schema_paths,
                    output,
                    dialect,
                    languages,
                    decimal_mode,
                    strict,
                    emit_openapi,
                    api_title,
                    api_version,
                },
            ) => {
                let config = SqlCodegenConfig {
                    schema_paths: schema_paths.clone(),
                    queries_dir: request.schema_path.clone(),
                    output_dir: output.clone(),
                    dialect: *dialect,
                    languages: languages.clone(),
                    decimal_mode: *decimal_mode,
                    strict: *strict,
                    emit_openapi: *emit_openapi,
                    api_title: api_title.clone(),
                    api_version: api_version.clone(),
                };
                Ok(Rendered::files(render_sql(&config, workspace)?))
            }
            _ => bail!(
                "Unsupported schema/target combination: {:?} -> {:?}",
                request.schema_kind,
                request.target
            ),
        }
    }

    fn generate_asyncapi_app(
        spec: &AsyncApiV3Spec,
        protocol: Protocol,
        language: TargetLanguage,
        output: &Path,
    ) -> Result<RenderedFile> {
        let code = match language {
            TargetLanguage::Python => generate_python_test_app(spec, protocol)?,
            TargetLanguage::TypeScript => generate_nodejs_test_app(spec, protocol)?,
            TargetLanguage::Rust => generate_rust_test_app(spec, protocol)?,
            TargetLanguage::Ruby => generate_ruby_test_app(spec, protocol)?,
            TargetLanguage::Php => generate_php_test_app(spec, protocol)?,
            TargetLanguage::Elixir => generate_elixir_test_app(spec, protocol)?,
        };

        Ok(RenderedFile::generated(
            output.to_path_buf(),
            format!("{} AsyncAPI test app", language_name(language)),
            language,
            &code,
        ))
    }

    fn generate_asyncapi_handler(
        spec: &AsyncApiV3Spec,
        protocol: Protocol,
        language: TargetLanguage,
        output: &Path,
    ) -> Result<RenderedFile> {
        let code = match language {
            TargetLanguage::Python => generate_python_handler_app(spec, protocol)?,
            TargetLanguage::TypeScript => generate_nodejs_handler_app(spec, protocol)?,
            TargetLanguage::Ruby => generate_ruby_handler_app(spec, protocol)?,
            TargetLanguage::Rust => generate_rust_handler_app(spec, protocol)?,
            TargetLanguage::Php => generate_php_handler_app(spec, protocol)?,
            TargetLanguage::Elixir => generate_elixir_handler_app(spec, protocol)?,
        };

        Ok(RenderedFile::skeleton(
            output.to_path_buf(),
            format!("{} AsyncAPI handler", language_name(language)),
            language,
            &code,
        ))
    }

    fn generate_asyncapi_bundle(spec: &AsyncApiV3Spec, protocol: Protocol, output: &Path) -> Result<Vec<RenderedFile>> {
        let mut assets = Vec::new();

        let fixtures_dir = output.join("testing_data");
        assets.extend(render_fixtures(spec, &fixtures_dir, protocol)?);

        let app_dir = output.join("apps");
        let app_name = format!("{}-asyncapi", spec.info.title.to_kebab_case());
        for (language, extension) in [
            (TargetLanguage::Python, "py"),
            (TargetLanguage::TypeScript, "ts"),
            (TargetLanguage::Rust, "rs"),
            (TargetLanguage::Ruby, "rb"),
            (TargetLanguage::Php, "php"),
            (TargetLanguage::Elixir, "ex"),
        ] {
            let path = output_path(&app_dir, &app_name, extension);
            assets.push(Self::generate_asyncapi_app(spec, protocol, language, &path)?);
        }

        Ok(assets)
    }

    fn generate_openrpc_handler(
        spec: &super::openrpc::spec_parser::OpenRpcSpec,
        language: TargetLanguage,
        output: &Path,
    ) -> Result<RenderedFile> {
        let code = match language {
            TargetLanguage::Python => generate_openrpc_python_handler(spec)?,
            TargetLanguage::TypeScript => generate_openrpc_typescript_handler(spec)?,
            TargetLanguage::Rust => generate_openrpc_rust_handler(spec)?,
            TargetLanguage::Ruby => generate_openrpc_ruby_handler(spec)?,
            TargetLanguage::Php => generate_openrpc_php_handler(spec)?,
            TargetLanguage::Elixir => generate_openrpc_elixir_handler(spec)?,
        };

        Ok(RenderedFile::skeleton(
            output.to_path_buf(),
            format!("{} JSON-RPC handlers", language_name(language)),
            language,
            &code,
        ))
    }

    fn generate_graphql_code(
        schema_path: &Path,
        language: TargetLanguage,
        output: &Path,
        target: &str,
    ) -> Result<Vec<RenderedFile>> {
        let parsed_schema =
            parse_graphql_schema(schema_path).with_context(|| format!("Failed to parse {}", schema_path.display()))?;

        let code = match language {
            TargetLanguage::Python => {
                let generator = PythonGenerator;
                match target {
                    "types" => generator.generate_types(&parsed_schema)?,
                    "resolvers" => generator.generate_resolvers(&parsed_schema)?,
                    "schema" => generator.generate_schema_definition(&parsed_schema)?,
                    "all" => generator.generate_complete(&parsed_schema)?,
                    _ => generator.generate_complete(&parsed_schema)?,
                }
            }
            TargetLanguage::TypeScript => {
                let generator = TypeScriptGenerator;
                match target {
                    "types" => generator.generate_types(&parsed_schema)?,
                    "resolvers" => generator.generate_resolvers(&parsed_schema)?,
                    "schema" => generator.generate_schema_definition(&parsed_schema)?,
                    "all" => generator.generate_complete(&parsed_schema)?,
                    _ => generator.generate_complete(&parsed_schema)?,
                }
            }
            TargetLanguage::Rust => {
                let generator = RustGenerator::new();
                match target {
                    "types" => generator.generate_types(&parsed_schema)?,
                    "resolvers" => generator.generate_resolvers(&parsed_schema)?,
                    "schema" => generator.generate_schema_definition(&parsed_schema)?,
                    "all" => generator.generate_complete(&parsed_schema)?,
                    _ => generator.generate_complete(&parsed_schema)?,
                }
            }
            TargetLanguage::Ruby => {
                let generator = RubyGenerator;
                match target {
                    "types" => generator.generate_types(&parsed_schema)?,
                    "resolvers" => generator.generate_resolvers(&parsed_schema)?,
                    "schema" => generator.generate_schema_definition(&parsed_schema)?,
                    "rbs" => generator.generate_type_signatures(&parsed_schema)?,
                    "all" => generator.generate_complete(&parsed_schema)?,
                    _ => generator.generate_complete(&parsed_schema)?,
                }
            }
            TargetLanguage::Php => {
                let generator = PhpGenerator;
                match target {
                    "types" => generator.generate_types(&parsed_schema)?,
                    "resolvers" => generator.generate_resolvers(&parsed_schema)?,
                    "schema" => generator.generate_schema_definition(&parsed_schema)?,
                    "all" => generator.generate_complete(&parsed_schema)?,
                    _ => generator.generate_complete(&parsed_schema)?,
                }
            }
            TargetLanguage::Elixir => {
                let generator = ElixirGenerator;
                match target {
                    "types" => generator.generate_types(&parsed_schema)?,
                    "resolvers" => generator.generate_resolvers(&parsed_schema)?,
                    "schema" => generator.generate_schema_definition(&parsed_schema)?,
                    "all" => generator.generate_complete(&parsed_schema)?,
                    _ => generator.generate_complete(&parsed_schema)?,
                }
            }
        };

        let mut assets = vec![RenderedFile::generated(
            output.to_path_buf(),
            format!("{} GraphQL code", language_name(language)),
            language,
            &code,
        )];

        if language == TargetLanguage::Ruby && (target == "all" || target == "types" || target == "schema") {
            let generator = RubyGenerator;
            let rbs_code = generator.generate_type_signatures(&parsed_schema)?;

            let rbs_output = output.with_extension("rbs");

            assets.push(RenderedFile::generated(
                rbs_output,
                format!("{} GraphQL RBS types", language_name(language)),
                language,
                &rbs_code,
            ));
        }

        Ok(assets)
    }
}

fn server_file(directory: &Path, language: TargetLanguage, file: &ProjectFile) -> RenderedFile {
    let path = output_path(directory, file.name, file.extension);
    let name = language_name(language);
    match file.owner {
        Owner::Generator => {
            RenderedFile::generated(path, format!("{name} server ({})", file.name), language, &file.code)
        }
        Owner::User => RenderedFile::skeleton(path, format!("{name} server handlers"), language, &file.code),
    }
}

/// How generated files refer to their schema: the path below the project root, or the file name when
/// there is no root. An absolute path would make the output depend on the machine.
fn spec_name(schema: &Path, workspace: Option<&Workspace>) -> String {
    workspace
        .and_then(|workspace| schema.strip_prefix(workspace.root()).ok())
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| schema.file_name().map(Path::new))
        .unwrap_or(schema)
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

const fn language_name(language: TargetLanguage) -> &'static str {
    match language {
        TargetLanguage::Python => "Python",
        TargetLanguage::TypeScript => "Node.js",
        TargetLanguage::Rust => "Rust",
        TargetLanguage::Ruby => "Ruby",
        TargetLanguage::Php => "PHP",
        TargetLanguage::Elixir => "Elixir",
    }
}

impl std::fmt::Debug for CodegenTargetKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Server { language, .. } => f
                .debug_struct("Server")
                .field("language", language)
                .finish_non_exhaustive(),
            Self::AsyncFixtures { output } => f.debug_struct("AsyncFixtures").field("output", output).finish(),
            Self::AsyncTestApp { language, output } => f
                .debug_struct("AsyncTestApp")
                .field("language", language)
                .field("output", output)
                .finish(),
            Self::AsyncHandlers { language, output } => f
                .debug_struct("AsyncHandlers")
                .field("language", language)
                .field("output", output)
                .finish(),
            Self::AsyncAll { output } => f.debug_struct("AsyncAll").field("output", output).finish(),
            Self::JsonRpcHandlers { language, output } => f
                .debug_struct("JsonRpcHandlers")
                .field("language", language)
                .field("output", output)
                .finish(),
            Self::GraphQL {
                language,
                output,
                target,
            } => f
                .debug_struct("GraphQL")
                .field("language", language)
                .field("output", output)
                .field("target", target)
                .finish(),
            Self::Protobuf {
                language,
                output,
                target,
                include_paths,
            } => f
                .debug_struct("Protobuf")
                .field("language", language)
                .field("output", output)
                .field("target", target)
                .field("include_paths", include_paths)
                .finish(),
            Self::SqlHandlers {
                schema_paths,
                output,
                dialect,
                languages,
                emit_openapi,
                ..
            } => f
                .debug_struct("SqlHandlers")
                .field("schema_paths", schema_paths)
                .field("output", output)
                .field("dialect", dialect)
                .field("languages", languages)
                .field("emit_openapi", emit_openapi)
                .finish_non_exhaustive(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::rendered::FileOwner;
    use crate::quality::QualityValidator;
    use std::fs;
    use tempfile::tempdir;

    fn assert_rust_passes_quality_gates(code: &str) {
        let report = QualityValidator::new(TargetLanguage::Rust)
            .validate_all(code)
            .expect("rust quality validation should run");
        assert!(
            report.is_valid(),
            "generated Rust code should validate cleanly: {report}"
        );
    }

    #[test]
    fn a_schema_is_named_relative_to_the_project_root() {
        let dir = tempdir().unwrap();
        let workspace = Workspace::at(dir.path()).unwrap();
        let schema = workspace.root().join("api").join("openapi.yaml");
        assert_eq!(spec_name(&schema, Some(&workspace)), "api/openapi.yaml");
        assert_eq!(spec_name(&schema, None), "openapi.yaml");
        let root = workspace.root();
        let name = root.file_name().expect("a directory name").to_string_lossy();
        assert_eq!(spec_name(root, Some(&workspace)), name);
    }

    fn write_minimal_openapi_schema(path: &Path) {
        let spec = r#"
{
  "openapi": "3.0.3",
  "info": { "title": "Demo", "version": "1.0.0" },
  "paths": {
    "/ping": {
      "get": {
        "operationId": "ping",
        "responses": {
          "200": {
            "description": "ok",
            "content": {
              "application/json": {
                "schema": {
                  "type": "object",
                  "properties": { "message": { "type": "string" } },
                  "required": ["message"]
                }
              }
            }
          }
        }
      }
    }
  }
}
"#;
        fs::write(path, spec).unwrap();
    }

    #[test]
    fn generates_openapi_code_in_memory_when_no_output_path() {
        let dir = tempdir().unwrap();
        let schema_path = dir.path().join("openapi.json");
        write_minimal_openapi_schema(&schema_path);

        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::Server {
                language: TargetLanguage::Python,
                output: None,
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::InMemory(code) => {
                assert!(code.contains("Generated by Spikard OpenAPI code generator"));
                assert!(code.contains("ping"));
            }
            other => panic!("expected in-memory output, got {other:?}"),
        }
    }

    #[test]
    fn generates_an_openapi_project_when_output_path_provided() {
        let dir = tempdir().unwrap();
        let schema_path = dir.path().join("openapi.json");
        write_minimal_openapi_schema(&schema_path);

        let output_path = dir.path().join("generated");
        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::Server {
                language: TargetLanguage::Python,
                output: Some(output_path.clone()),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                let mut owners = Vec::new();
                for asset in assets {
                    assert!(asset.description.contains("Python"));
                    let content = fs::read_to_string(&asset.path).unwrap();
                    owners.push((asset.path, FileOwner::of(&content)));
                }
                let expected = [
                    ("__init__.py", FileOwner::Generated),
                    ("models.py", FileOwner::Generated),
                    ("routes.py", FileOwner::Generated),
                    ("handlers.py", FileOwner::Skeleton),
                ];
                assert_eq!(
                    owners,
                    expected.map(|(name, owner)| (output_path.join(name), Some(owner)))
                );
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unsupported_schema_target_combinations() {
        let dir = tempdir().unwrap();
        let schema_path = dir.path().join("openapi.json");
        write_minimal_openapi_schema(&schema_path);

        let err = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::AsyncFixtures {
                output: dir.path().join("out"),
            },
            dto: None,
        })
        .unwrap_err();

        assert!(err.to_string().contains("Unsupported schema/target combination"));
    }

    #[test]
    fn generates_openrpc_handlers_to_file() {
        let dir = tempdir().unwrap();
        let schema_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing_data/schemas/user-api.openrpc.json");

        let output_path = dir.path().join("handlers.ts");
        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::OpenRpc,
            target: CodegenTargetKind::JsonRpcHandlers {
                language: TargetLanguage::TypeScript,
                output: output_path.clone(),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                assert_eq!(assets.len(), 1);
                assert_eq!(assets[0].path, output_path);
                let contents = fs::read_to_string(&assets[0].path).unwrap();
                assert!(contents.contains("handleJsonRpcCall"));
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }

    #[test]
    fn generates_protobuf_python_code_to_file() {
        let dir = tempdir().unwrap();
        let schema_path = dir.path().join("test.proto");

        let proto_schema = r#"syntax = "proto3";

package test;

message TestMessage {
  string id = 1;
  string name = 2;
}
"#;
        fs::write(&schema_path, proto_schema).unwrap();

        let output_path = dir.path().join("test_pb.py");
        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::Protobuf,
            target: CodegenTargetKind::Protobuf {
                language: TargetLanguage::Python,
                output: output_path.clone(),
                target: "all".to_string(),
                include_paths: Vec::new(),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                assert_eq!(assets.len(), 1);
                assert_eq!(assets[0].path, output_path);
                let contents = fs::read_to_string(&assets[0].path).unwrap();
                assert!(contents.contains("DO NOT EDIT - Auto-generated by Spikard CLI"));
                assert!(contents.contains("from google.protobuf import message"));
                assert!(contents.contains("PROTOBUF_PACKAGE = \"test\""));
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }

    #[test]
    fn generated_rust_protobuf_passes_quality_validation() {
        let dir = tempdir().unwrap();
        let schema_path = dir.path().join("service.proto");
        fs::write(
            &schema_path,
            r#"syntax = "proto3";

package example;

message User {
  string id = 1;
  string name = 2;
}

service UserService {
  rpc GetUser (User) returns (User);
}
"#,
        )
        .unwrap();

        let output_path = dir.path().join("generated.rs");
        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::Protobuf,
            target: CodegenTargetKind::Protobuf {
                language: TargetLanguage::Rust,
                output: output_path.clone(),
                target: "all".to_string(),
                include_paths: Vec::new(),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                assert_eq!(assets.len(), 1);
                assert_eq!(assets[0].path, output_path);
                let contents = fs::read_to_string(&assets[0].path).unwrap();
                assert!(contents.contains("pub trait UserService"));
                assert_rust_passes_quality_gates(&contents);
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }

    #[test]
    fn generated_rust_openrpc_passes_quality_validation() {
        let dir = tempdir().unwrap();
        let schema_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing_data/schemas/user-api.openrpc.json");
        let output_path = dir.path().join("openrpc.rs");

        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::OpenRpc,
            target: CodegenTargetKind::JsonRpcHandlers {
                language: TargetLanguage::Rust,
                output: output_path.clone(),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                assert_eq!(assets.len(), 1);
                assert_eq!(assets[0].path, output_path);
                let contents = fs::read_to_string(&assets[0].path).unwrap();
                assert!(contents.contains("pub async fn handle_jsonrpc_call"));
                assert!(contents.contains("pub fn register_jsonrpc_route"));
                assert_rust_passes_quality_gates(&contents);
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }

    #[test]
    fn generated_rust_asyncapi_passes_quality_validation() {
        let dir = tempdir().unwrap();
        let schema_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing_data/schemas/chat-service.asyncapi.yaml");
        let output_path = dir.path().join("asyncapi.rs");

        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncHandlers {
                language: TargetLanguage::Rust,
                output: output_path.clone(),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                assert_eq!(assets.len(), 1);
                assert_eq!(assets[0].path, output_path);
                let contents = fs::read_to_string(&assets[0].path).unwrap();
                assert!(contents.contains("pub fn register_asyncapi_routes"));
                assert!(contents.contains("pub fn build_app() -> App"));
                assert_rust_passes_quality_gates(&contents);
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }

    #[test]
    fn generated_rust_openapi_passes_quality_validation() {
        let dir = tempdir().unwrap();
        let schema_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing_data/schemas/todo-api.openapi.yaml");
        let output_path = dir.path().join("openapi");

        let outcome = CodegenEngine::execute(CodegenRequest {
            schema_path,
            schema_kind: SchemaKind::OpenApi,
            target: CodegenTargetKind::Server {
                language: TargetLanguage::Rust,
                output: Some(output_path.clone()),
            },
            dto: None,
        })
        .unwrap();

        match outcome {
            CodegenOutcome::Files(assets) => {
                let names: Vec<_> = assets.iter().map(|asset| asset.path.clone()).collect();
                assert_eq!(
                    names,
                    ["mod", "models", "routes", "handlers", "client", "tests"]
                        .map(|name| output_path.join(format!("{name}.rs")))
                );
                let code: String = names.iter().map(|path| fs::read_to_string(path).unwrap()).collect();
                QualityValidator::new(TargetLanguage::Rust)
                    .check_project(&output_path)
                    .expect("the files fit together");
                assert!(code.contains(
                    "pub fn build_app(handlers: impl Handlers, security: &Security) -> Result<App, AppError>"
                ));
                assert!(code.contains("pub struct AuthErrorResponse"));
            }
            other => panic!("expected file output, got {other:?}"),
        }
    }
}
