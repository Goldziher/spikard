//! Project operations: scaffolding, validation, toolchain checks and the support matrix.

#![allow(
    clippy::empty_enums,
    reason = "the `Deserialize` derive of a request without fields emits one"
)]

use super::error::OperationError;
use super::options::Language;
use super::plan::{self, FileReport, WriteOptions};
use crate::codegen::{detect_primary_protocol, parse_asyncapi_schema};
use crate::coordinates::{self, PACKAGE_VERSION, PackageCoordinate, SupportTier};
use crate::doctor::{self as toolchains, DoctorReport, DoctorRequest};
use crate::init::{InitEngine, InitError, InitRequest};
use crate::workspace::{ProjectPath, Workspace};
use anyhow::Context;
use clap::Args;
use serde::{Deserialize, Serialize};
use std::path::Path;

const DOCUMENTATION_URL: &str = "https://goldziher.github.io/spikard";

/// Create a new Spikard project.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct InitProjectRequest {
    /// Name of the project to create
    #[cfg_attr(feature = "mcp", schemars(example = &"my_api"))]
    pub name: String,

    /// Language of the project
    #[arg(long = "lang", short = 'l', value_enum, default_value_t)]
    #[serde(default)]
    pub language: Language,

    /// Directory in which the project directory is created
    #[arg(long = "dir", short = 'd', default_value_os_t = default_directory())]
    #[serde(default = "default_directory")]
    pub directory: ProjectPath,

    /// Report what would be written and write nothing
    #[arg(long)]
    #[serde(default)]
    pub dry_run: bool,

    /// Replace files that exist in the project directory
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

/// Validate an `AsyncAPI` schema.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ValidateAsyncapiRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(example = &"api/asyncapi.yaml"))]
    pub schema: ProjectPath,
}

/// Show the languages, packages and generators that Spikard supports.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct FeaturesRequest {}

fn default_directory() -> ProjectPath {
    ProjectPath::from(".")
}

/// Result of creating a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct InitResult {
    /// Whether this is only the plan and nothing was written
    pub dry_run: bool,
    /// Every file of the project, sorted by path
    pub files: Vec<FileReport>,
    /// What to do next, such as installing dependencies
    pub next_steps: Vec<String>,
    /// What to check although the run succeeded, such as files that were left as they are
    pub warnings: Vec<String>,
}

/// Summary of a valid `AsyncAPI` schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct AsyncApiValidationSummary {
    /// Version of the `AsyncAPI` specification
    pub spec_version: String,
    /// Title of the API
    pub title: String,
    /// Version of the API
    pub api_version: String,
    /// Protocol of the first server
    pub primary_protocol: String,
    /// Number of channels
    pub channel_count: usize,
}

/// What this version of Spikard supports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct FeatureSummary {
    /// Version of the CLI, and of the packages it refers to
    pub version: String,
    /// The Rust crate that every binding wraps
    pub core: LanguageSupport,
    /// Every language binding
    pub language_bindings: Vec<LanguageSupport>,
    /// Address of the documentation
    pub documentation_url: String,
}

/// Package and tool support of one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct LanguageSupport {
    /// Identifier of the language, as accepted by `--lang` if there is a generator or a scaffold
    pub id: String,
    /// Name of the language
    pub name: String,
    /// Registry that serves the package
    pub registry: String,
    /// Package name in the registry
    pub package: String,
    /// How to install the package
    pub install: String,
    /// Support tier of the binding for 1.0; absent for the Rust core
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<SupportTier>,
    /// Whether `spikard generate` supports the language
    pub has_generator: bool,
    /// Whether `spikard init` supports the language
    pub has_scaffold: bool,
    /// What is generated for the language from each kind of schema; empty without a generator
    pub generates: Vec<InputSupport>,
}

/// What is generated from one kind of schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct InputSupport {
    /// Kind of schema
    pub input: SpecInput,
    /// Generated artifacts
    pub outputs: Vec<GeneratedOutput>,
}

/// Kind of schema that code is generated from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum SpecInput {
    Openapi,
    Asyncapi,
    Openrpc,
    Graphql,
    Protobuf,
    Sql,
}

/// Generated artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum GeneratedOutput {
    Handlers,
    Fixtures,
    Types,
    Resolvers,
    Schema,
    TypeSignatures,
    Messages,
    Services,
    Routes,
    OpenapiSpec,
    Sidecar,
}

/// Create a new project.
///
/// # Errors
///
/// Returns an error if the name is not valid for the language, the project directory holds one of the
/// files already or a file cannot be written.
pub fn init_project(workspace: &Workspace, request: &InitProjectRequest) -> Result<InitResult, OperationError> {
    let plan = InitEngine::plan(&InitRequest {
        project_dir: workspace.resolve(&request.directory)?.join(&request.name),
        project_name: request.name.clone(),
        language: request.language.into(),
        schema_path: None,
    })
    .map_err(|error| match error.downcast_ref::<InitError>() {
        Some(InitError::InvalidProjectName { .. }) => OperationError::InvalidProjectName {
            reason: error.to_string(),
        },
        _ => OperationError::Failed(error),
    })?;
    let options = WriteOptions::new(request.dry_run, request.force);
    let files = plan::run(workspace, plan.files, options)?;
    Ok(InitResult {
        dry_run: !options.writes(),
        warnings: plan::warnings(&files),
        files,
        next_steps: plan.next_steps,
    })
}

/// Validate an `AsyncAPI` schema.
///
/// # Errors
///
/// Returns an error if the schema is not valid or no protocol can be determined.
pub fn validate_asyncapi(
    workspace: &Workspace,
    request: &ValidateAsyncapiRequest,
) -> Result<AsyncApiValidationSummary, OperationError> {
    let path = plan::input(workspace, &request.schema)?;
    summarize_asyncapi(&path).map_err(|error| OperationError::InvalidInput { path, error })
}

fn summarize_asyncapi(path: &Path) -> anyhow::Result<AsyncApiValidationSummary> {
    let spec = parse_asyncapi_schema(path).context("Failed to parse AsyncAPI schema")?;
    let protocol = detect_primary_protocol(&spec)?;

    Ok(AsyncApiValidationSummary {
        spec_version: "3.0.0".to_string(),
        title: spec.info.title,
        api_version: spec.info.version,
        primary_protocol: format!("{protocol:?}"),
        channel_count: spec.channels.len(),
    })
}

/// Find the language tools of a project and run its checks.
///
/// # Errors
///
/// Returns an error if the project cannot be inspected. A failed check is part of the report.
pub fn doctor(workspace: &Workspace, request: &DoctorRequest) -> Result<DoctorReport, OperationError> {
    let directory = workspace.resolve(&request.directory)?;
    Ok(toolchains::run(&directory, &request.languages)?)
}

/// Describe the languages, packages and generators that this version supports.
#[must_use]
pub fn features(_request: &FeaturesRequest) -> FeatureSummary {
    FeatureSummary {
        version: PACKAGE_VERSION.to_string(),
        core: language_support(&coordinates::RUST),
        language_bindings: coordinates::BINDINGS.iter().map(language_support).collect(),
        documentation_url: DOCUMENTATION_URL.to_string(),
    }
}

fn language_support(coordinate: &PackageCoordinate) -> LanguageSupport {
    // ~keep The generators and the scaffolds both cover exactly the languages of `Language`.
    let language = Language::ALL
        .into_iter()
        .find(|language| language.id() == coordinate.id);
    LanguageSupport {
        id: coordinate.id.to_string(),
        name: coordinate.name.to_string(),
        registry: coordinate.registry.to_string(),
        package: coordinate.package.to_string(),
        install: coordinate.install_instruction(),
        tier: coordinate.tier,
        has_generator: language.is_some(),
        has_scaffold: language.is_some(),
        generates: language.map_or_else(Vec::new, generated_outputs),
    }
}

fn generated_outputs(language: Language) -> Vec<InputSupport> {
    use GeneratedOutput::{
        Fixtures, Handlers, Messages, OpenapiSpec, Resolvers, Routes, Schema, Services, Sidecar, TypeSignatures, Types,
    };

    let mut graphql = vec![Types, Resolvers, Schema];
    if language == Language::Ruby {
        graphql.push(TypeSignatures);
    }
    let (asyncapi, openrpc) = if matches!(language, Language::Php | Language::Elixir) {
        (vec![Fixtures], vec![Handlers])
    } else {
        (vec![Types, Handlers, Fixtures], vec![Types, Handlers])
    };
    [
        (SpecInput::Openapi, vec![Types, Handlers]),
        (SpecInput::Asyncapi, asyncapi),
        (SpecInput::Openrpc, openrpc),
        (SpecInput::Graphql, graphql),
        (SpecInput::Protobuf, vec![Messages, Services]),
        (SpecInput::Sql, vec![Routes, OpenapiSpec, Sidecar]),
    ]
    .into_iter()
    .map(|(input, outputs)| InputSupport { input, outputs })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_list_every_binding_and_generator() {
        let summary = features(&FeaturesRequest {});

        assert_eq!(summary.language_bindings.len(), 14);
        let with_generator: Vec<&str> = std::iter::once(&summary.core)
            .chain(&summary.language_bindings)
            .filter(|language| language.has_generator)
            .map(|language| language.id.as_str())
            .collect();
        assert_eq!(
            with_generator,
            ["rust", "python", "typescript", "ruby", "php", "elixir"]
        );
        for language in std::iter::once(&summary.core).chain(&summary.language_bindings) {
            assert_eq!(
                language.has_generator,
                !language.generates.is_empty(),
                "{}",
                language.id
            );
            assert_eq!(language.tier.is_none(), language.id == "rust", "{}", language.id);
        }
    }

    #[test]
    fn only_ruby_generates_type_signatures() {
        for language in Language::ALL {
            let has_signatures = generated_outputs(language)
                .iter()
                .any(|support| support.outputs.contains(&GeneratedOutput::TypeSignatures));
            assert_eq!(has_signatures, language == Language::Ruby, "{language}");
        }
    }

    #[test]
    fn the_previews_generate_no_handlers_for_channels() {
        for language in Language::ALL {
            let has_handlers = generated_outputs(language).iter().any(|support| {
                support.input == SpecInput::Asyncapi && support.outputs.contains(&GeneratedOutput::Handlers)
            });
            let is_preview = matches!(language, Language::Php | Language::Elixir);
            assert_eq!(has_handlers, !is_preview, "{language}");
        }
    }

    #[test]
    fn init_creates_the_project_in_the_directory() {
        let directory = tempfile::tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");
        let request: InitProjectRequest =
            serde_json::from_value(serde_json::json!({ "name": "demo", "directory": "projects" })).expect("request");

        let result = init_project(&workspace, &request).expect("create project");

        assert!(!result.next_steps.is_empty());
        let manifest = workspace.root().join("projects/demo/pyproject.toml");
        assert!(result.files.iter().any(|file| file.path == manifest));
        assert!(result.files.iter().all(|file| file.path.is_file()));

        let error = init_project(&workspace, &request).expect_err("the files exist");
        assert!(matches!(error, OperationError::WriteConflict { .. }), "{error}");
    }

    #[test]
    fn an_invalid_project_name_is_a_usage_error() {
        let directory = tempfile::tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");
        for name in ["../demo", "my-api", ""] {
            let request = serde_json::from_value(serde_json::json!({ "name": name })).expect("request");
            let error = init_project(&workspace, &request).expect_err(name);
            assert!(
                matches!(error, OperationError::InvalidProjectName { .. }),
                "{name}: {error}"
            );
        }
    }
}
