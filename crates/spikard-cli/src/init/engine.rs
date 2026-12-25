//! Orchestration engine for project initialization.
//!
//! This module provides the `InitEngine` which manages the end-to-end
//! initialization workflow: request validation, scaffolder selection,
//! file creation, and user guidance generation.

use super::scaffolder::{BIND_ADDRESS_NOTE, ScaffoldedFile};
use crate::codegen::{RenderedFile, TargetLanguage};
use crate::coordinates::{self, PackageCoordinate};
use crate::transaction::{self, NewFile, TransactionError};
use crate::workspace::PROJECT_FILE;
use anyhow::{Context, Result, bail};
use std::path::PathBuf;
use thiserror::Error;

/// Schema of a new project that is not made from one.
const EXAMPLE_SCHEMA: &str = "api/openapi.yaml";

const DOCUMENTATION_URL: &str = "https://goldziher.github.io/spikard/";

/// Starts the development MCP server. It finds the project through `spikard.toml`, so it needs no `--root`.
const MCP_CONFIG: &str = r#"{
  "mcpServers": {
    "spikard": {
      "command": "spikard",
      "args": ["mcp"]
    }
  }
}
"#;

/// Errors that can occur during project initialization.
#[derive(Debug, Error)]
pub enum InitError {
    /// Project name does not conform to language-specific naming conventions
    #[error("Invalid project name '{name}': {reason}")]
    InvalidProjectName { name: String, reason: String },

    /// The project directory holds one of the files of the project
    #[error("'{path}' already exists")]
    FileAlreadyExists { path: PathBuf },
}

/// Request to initialize a new Spikard project.
///
/// # Fields
///
/// - `project_name`: The name of the project (used for packages, modules, etc.)
/// - `language`: Target implementation language
/// - `project_dir`: Root directory where the project will be created
/// - `schema`: The API schema of the project, if it already has one
///
/// # Example
///
/// ```ignore
/// use spikard_cli::init::InitRequest;
/// use spikard_cli::codegen::TargetLanguage;
/// use std::path::PathBuf;
///
/// let request = InitRequest {
///     project_name: "my_api".to_string(),
///     language: TargetLanguage::Python,
///     project_dir: PathBuf::from("."),
///     schema: None,
/// };
/// ```
#[derive(Debug, Clone)]
pub struct InitRequest {
    /// The name of the project to be created
    pub project_name: String,
    /// Target programming language for the project
    pub language: TargetLanguage,
    /// Directory where the project will be initialized
    pub project_dir: PathBuf,
    /// The API schema of the project, or `None` for an example
    pub schema: Option<InitSchema>,
}

/// The API schema that a project is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitSchema {
    /// Name of the `generate` subcommand and of the table in `spikard.toml`, such as `openapi`
    pub generator: &'static str,
    /// Kind of the schema in `spikard validate`, such as `openapi`
    pub kind: &'static str,
    /// Path below the project directory, separated by `/`
    pub path: String,
    /// Content to write there, or `None` if the file is in the project directory already
    pub content: Option<String>,
}

/// Response from a successful project initialization.
///
/// # Fields
///
/// - `files_created`: Paths to all files that were created
/// - `next_steps`: User-friendly instructions for what to do next
///
/// # Example
///
/// ```ignore
/// let response = InitEngine::execute(request)?;
/// assert!(!response.files_created.is_empty());
/// assert!(!response.next_steps.is_empty());
/// ```
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct InitResponse {
    /// Absolute paths to all files that were created
    pub files_created: Vec<PathBuf>,
    /// Next steps to guide the user (e.g., "cd `my_api`", "pip install", etc.)
    pub next_steps: Vec<String>,
}

/// Files of a new project that are not written yet, and what the user does next.
#[derive(Debug, Clone)]
pub struct InitPlan {
    /// Files of the project
    pub files: Vec<RenderedFile>,
    /// Next steps to guide the user
    pub next_steps: Vec<String>,
}

const fn coordinate(language: TargetLanguage) -> PackageCoordinate {
    match language {
        TargetLanguage::Python => coordinates::PYTHON,
        TargetLanguage::TypeScript => coordinates::TYPESCRIPT,
        TargetLanguage::Rust => coordinates::RUST,
        TargetLanguage::Ruby => coordinates::RUBY,
        TargetLanguage::Php => coordinates::PHP,
        TargetLanguage::Elixir => coordinates::ELIXIR,
    }
}

/// The files that every language gets: the project file, the schema that it refers to and the files for agents.
fn project_files(request: &InitRequest) -> Vec<ScaffoldedFile> {
    let schema = request
        .schema
        .clone()
        .unwrap_or_else(|| example_schema(&request.project_name));
    let mut files = vec![
        ScaffoldedFile::new(PROJECT_FILE.into(), project_file(request.language, &schema)),
        ScaffoldedFile::new("AGENTS.md".into(), agents_file(request, &schema)),
        ScaffoldedFile::new(".mcp.json".into(), MCP_CONFIG.to_string()),
    ];
    if let Some(content) = schema.content {
        files.push(ScaffoldedFile::new(schema.path.into(), content));
    }
    files
}

fn project_file(language: TargetLanguage, schema: &InitSchema) -> String {
    format!(
        r#"# What `spikard generate` generates. Relative paths start at the directory of this file.

[generate]
lang = "{lang}"
out = "generated"

[[generate.{generator}]]
schema = {path}
"#,
        lang = coordinate(language).id,
        generator = schema.generator,
        path = toml::Value::from(schema.path.as_str()),
    )
}

/// Commands of a new project.
struct Commands {
    install: &'static str,
    run: String,
    test: &'static str,
}

fn commands(request: &InitRequest) -> Commands {
    let (install, run, test) = match request.language {
        TargetLanguage::Python => (
            "uv sync",
            format!("uv run python -m {}.app", request.project_name),
            "uv run pytest",
        ),
        TargetLanguage::TypeScript => ("pnpm install", "pnpm dev".to_string(), "pnpm test:run"),
        TargetLanguage::Rust => ("cargo fetch", "cargo run".to_string(), "cargo test"),
        TargetLanguage::Ruby => (
            "bundle install",
            "bundle exec ruby bin/server".to_string(),
            "bundle exec rspec",
        ),
        TargetLanguage::Php => ("composer install", "php bin/server.php".to_string(), "composer test"),
        TargetLanguage::Elixir => ("mix deps.get", "mix run --no-halt run.exs".to_string(), "mix test"),
    };
    Commands { install, run, test }
}

/// What a coding agent has to know about the project.
fn agents_file(request: &InitRequest, schema: &InitSchema) -> String {
    let Commands { install, run, test } = commands(request);
    let InitSchema { kind, path, .. } = schema;
    format!(
        r"# {name}

An HTTP service in {language}, built with Spikard.

## Commands

| Task | Command |
| --- | --- |
| Install the dependencies | `{install}` |
| Run the server | `{run}` |
| Run the tests | `{test}` |
| Check the schema | `spikard validate {kind} {path}` |
| Generate the code again | `spikard generate` |

{BIND_ADDRESS_NOTE}

## Generated code

- `{path}` is the source of the API. Change it first, then generate the code again.
- `{PROJECT_FILE}` lists what is generated, from which schema and to which directory.
- `generated/` holds the result. The header of each file says whether it is replaced on every run or yours to
  edit. `spikard generate --dry-run` shows what happens to each file and writes nothing.
- `.mcp.json` starts the Spikard development server for MCP clients, with one tool for each command.

Documentation: <{DOCUMENTATION_URL}>
",
        name = request.project_name,
        language = coordinate(request.language).name,
    )
}

/// A small `OpenAPI` document, so that `spikard generate` works in a new project.
fn example_schema(project_name: &str) -> InitSchema {
    let content = format!(
        r##"openapi: 3.0.3
info:
  title: "{project_name}"
  version: 0.1.0
paths:
  /health:
    get:
      operationId: getHealth
      responses:
        "200":
          description: The service is running
          content:
            application/json:
              schema:
                $ref: "#/components/schemas/Health"
components:
  schemas:
    Health:
      type: object
      required: [status]
      properties:
        status:
          type: string
"##
    );
    InitSchema {
        generator: "openapi",
        kind: "openapi",
        path: EXAMPLE_SCHEMA.to_string(),
        content: Some(content),
    }
}

/// Orchestrates the project initialization workflow.
///
/// # Overview
///
/// `InitEngine` is the main entry point for the `spikard init` command.
/// It handles:
///
/// 1. **Validation**: Ensures project name and paths are valid
/// 2. **Scaffolder Selection**: Routes to the correct language scaffolder
/// 3. **File Creation**: Writes all scaffolded files to disk, or none
/// 4. **Guidance**: Returns user-friendly next steps
///
/// # Validation Rules
///
/// - **Project Name**: Must be a valid identifier in the target language
/// - **Directory**: The project directory may exist, but none of the project's files
///
/// # Architecture
///
/// The engine does not generate code itself; instead, it delegates to
/// language-specific `ProjectScaffolder` implementations. This keeps
/// the engine lightweight and allows independent evolution of language support.
///
/// # Example
///
/// ```ignore
/// use spikard_cli::init::{InitEngine, InitRequest};
/// use spikard_cli::codegen::TargetLanguage;
/// use std::path::PathBuf;
///
/// let request = InitRequest {
///     project_name: "my_api".to_string(),
///     language: TargetLanguage::Python,
///     project_dir: PathBuf::from("."),
///     schema: None,
/// };
///
/// let response = InitEngine::execute(request)?;
/// assert!(!response.files_created.is_empty());
/// ```
pub struct InitEngine;

impl InitEngine {
    /// Execute the project initialization workflow.
    ///
    /// This method is the primary entry point for initializing a new Spikard project.
    /// It validates the request, selects the appropriate scaffolder, generates files,
    /// writes them to disk, and returns guidance for next steps.
    ///
    /// # Arguments
    ///
    /// - `request`: An `InitRequest` specifying project name, language, and location
    ///
    /// # Returns
    ///
    /// On success, returns an `InitResponse` with created file paths and next steps.
    /// On failure, returns an error detailing what went wrong.
    ///
    /// # Errors
    ///
    /// - `InvalidProjectName`: If the project name is not valid for the target language
    /// - `FileAlreadyExists`: If the project directory holds one of the files already
    /// - Any other error if a file cannot be written
    ///
    /// # Side Effects
    ///
    /// This method creates the project directory, unless it exists, and all scaffolded files on disk.
    /// After an error the disk is as it was.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let request = InitRequest {
    ///     project_name: "my_api".to_string(),
    ///     language: TargetLanguage::Python,
    ///     project_dir: PathBuf::from("."),
    ///     schema: None,
    /// };
    ///
    /// let response = InitEngine::execute(request)?;
    /// # Ok::<(), anyhow::Error>(())
    /// ```
    pub fn execute(mut request: InitRequest) -> Result<InitResponse> {
        request.project_dir = std::path::absolute(&request.project_dir)
            .with_context(|| format!("Failed to resolve {}", request.project_dir.display()))?;
        let plan = Self::plan(&request)?;
        let files: Vec<NewFile> = plan
            .files
            .into_iter()
            .map(|file| NewFile {
                path: file.path,
                content: file.content,
                replace: false,
            })
            .collect();
        transaction::write_all(&request.project_dir, &files).map_err(|error| match error {
            TransactionError::Exists { path } => anyhow::Error::from(InitError::FileAlreadyExists { path }),
            error => anyhow::Error::from(error),
        })?;
        Ok(InitResponse {
            files_created: files.into_iter().map(|file| file.path).collect(),
            next_steps: plan.next_steps,
        })
    }

    /// Render the files of a new project without writing anything.
    ///
    /// The project directory may exist: the caller compares the files with what is there.
    ///
    /// # Errors
    ///
    /// Returns an error if the project name is not valid for the language or a file cannot be rendered.
    pub fn plan(request: &InitRequest) -> Result<InitPlan> {
        Self::validate_project_name(&request.project_name, request.language)?;

        let scaffolder = Self::get_scaffolder(request.language);
        let files = scaffolder
            .scaffold(&request.project_dir, &request.project_name)
            .context("Failed to scaffold project files")?
            .into_iter()
            .chain(project_files(request))
            .map(|file| {
                RenderedFile::scaffolded(
                    request.project_dir.join(&file.path),
                    "Project file".to_string(),
                    file.content,
                )
            })
            .collect();
        Ok(InitPlan {
            files,
            next_steps: scaffolder.next_steps(&request.project_name),
        })
    }

    /// Get the appropriate scaffolder for a language
    fn get_scaffolder(language: TargetLanguage) -> Box<dyn super::scaffolder::ProjectScaffolder> {
        match language {
            TargetLanguage::Python => Box::new(super::python::PythonScaffolder),
            TargetLanguage::TypeScript => Box::new(super::typescript::TypeScriptScaffolder),
            TargetLanguage::Rust => Box::new(super::rust_lang::RustScaffolder),
            TargetLanguage::Ruby => Box::new(super::ruby::RubyScaffolder),
            TargetLanguage::Php => Box::new(super::php::PhpScaffolder),
            TargetLanguage::Elixir => Box::new(super::elixir::ElixirScaffolder),
        }
    }

    /// Validate that a project name is appropriate for the target language.
    ///
    /// Naming rules vary by language:
    ///
    /// - **Python**: Lowercase, alphanumeric + underscore, no leading digit
    /// - **TypeScript**: Must be valid npm package name (lowercase, hyphen OK)
    /// - **Ruby**: `Snake_case`, no leading digit
    /// - **Rust**: `Snake_case`, alphanumeric + underscore, no leading digit
    /// - **PHP**: Alphanumeric + underscore, no leading digit
    ///
    /// # Arguments
    ///
    /// - `project_name`: The name to validate
    /// - `language`: The target language whose rules apply
    ///
    /// # Returns
    ///
    /// Returns `Ok(())` if the name is valid, otherwise returns a descriptive error.
    ///
    /// # Errors
    ///
    /// Returns an error that names the rule the project name breaks.
    #[allow(clippy::too_many_lines, reason = "one flat sequence of cases")]
    pub fn validate_project_name(project_name: &str, language: TargetLanguage) -> Result<()> {
        if project_name.is_empty() {
            bail!(InitError::InvalidProjectName {
                name: project_name.to_string(),
                reason: "Project name cannot be empty".to_string(),
            });
        }

        match language {
            TargetLanguage::Python => {
                if !project_name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Python project names must contain only lowercase letters, digits, and underscores"
                            .to_string(),
                    });
                }
                if project_name.starts_with(|c: char| c.is_ascii_digit()) {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Python project names cannot start with a digit".to_string(),
                    });
                }
            }
            TargetLanguage::TypeScript => {
                if !project_name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "TypeScript project names must contain only lowercase letters, digits, and hyphens"
                            .to_string(),
                    });
                }
            }
            TargetLanguage::Rust => {
                if !project_name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Rust project names must contain only lowercase letters, digits, and underscores"
                            .to_string(),
                    });
                }
                if project_name.starts_with(|c: char| c.is_ascii_digit()) {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Rust project names cannot start with a digit".to_string(),
                    });
                }
            }
            TargetLanguage::Ruby => {
                if !project_name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Ruby project names must contain only lowercase letters, digits, and underscores"
                            .to_string(),
                    });
                }
                if project_name.starts_with(|c: char| c.is_ascii_digit()) {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Ruby project names cannot start with a digit".to_string(),
                    });
                }
            }
            TargetLanguage::Php => {
                if !project_name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "PHP project names must contain only alphanumeric characters and underscores"
                            .to_string(),
                    });
                }
                if project_name.starts_with(|c: char| c.is_ascii_digit()) {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "PHP project names cannot start with a digit".to_string(),
                    });
                }
            }
            TargetLanguage::Elixir => {
                if !project_name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Elixir project names must contain only lowercase letters, digits, and underscores"
                            .to_string(),
                    });
                }
                if project_name.starts_with(|c: char| c.is_ascii_digit()) {
                    bail!(InitError::InvalidProjectName {
                        name: project_name.to_string(),
                        reason: "Elixir project names cannot start with a digit".to_string(),
                    });
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_python_project_name_valid() {
        assert!(InitEngine::validate_project_name("my_api", TargetLanguage::Python).is_ok());
        assert!(InitEngine::validate_project_name("api_v2", TargetLanguage::Python).is_ok());
        assert!(InitEngine::validate_project_name("a", TargetLanguage::Python).is_ok());
    }

    #[test]
    fn test_validate_python_project_name_invalid() {
        assert!(InitEngine::validate_project_name("MyApi", TargetLanguage::Python).is_err());
        assert!(InitEngine::validate_project_name("2api", TargetLanguage::Python).is_err());
        assert!(InitEngine::validate_project_name("my-api", TargetLanguage::Python).is_err());
        assert!(InitEngine::validate_project_name("", TargetLanguage::Python).is_err());
    }

    #[test]
    fn test_validate_typescript_project_name_valid() {
        assert!(InitEngine::validate_project_name("my-api", TargetLanguage::TypeScript).is_ok());
        assert!(InitEngine::validate_project_name("api", TargetLanguage::TypeScript).is_ok());
    }

    #[test]
    fn test_validate_typescript_project_name_invalid() {
        assert!(InitEngine::validate_project_name("MyApi", TargetLanguage::TypeScript).is_err());
        assert!(InitEngine::validate_project_name("my_api", TargetLanguage::TypeScript).is_err());
    }

    #[test]
    fn test_validate_rust_project_name_valid() {
        assert!(InitEngine::validate_project_name("my_api", TargetLanguage::Rust).is_ok());
        assert!(InitEngine::validate_project_name("api", TargetLanguage::Rust).is_ok());
    }

    #[test]
    fn test_validate_rust_project_name_invalid() {
        assert!(InitEngine::validate_project_name("MyApi", TargetLanguage::Rust).is_err());
        assert!(InitEngine::validate_project_name("2api", TargetLanguage::Rust).is_err());
        assert!(InitEngine::validate_project_name("my-api", TargetLanguage::Rust).is_err());
    }

    #[test]
    fn test_validate_ruby_project_name_valid() {
        assert!(InitEngine::validate_project_name("my_api", TargetLanguage::Ruby).is_ok());
    }

    #[test]
    fn test_validate_ruby_project_name_invalid() {
        assert!(InitEngine::validate_project_name("2api", TargetLanguage::Ruby).is_err());
    }

    #[test]
    fn test_validate_php_project_name_valid() {
        assert!(InitEngine::validate_project_name("my_api", TargetLanguage::Php).is_ok());
        assert!(InitEngine::validate_project_name("MyApi", TargetLanguage::Php).is_ok());
    }

    #[test]
    fn test_validate_php_project_name_invalid() {
        assert!(InitEngine::validate_project_name("2api", TargetLanguage::Php).is_err());
    }

    #[test]
    fn test_validate_elixir_project_name_valid() {
        assert!(InitEngine::validate_project_name("my_api", TargetLanguage::Elixir).is_ok());
    }

    #[test]
    fn test_validate_elixir_project_name_invalid() {
        assert!(InitEngine::validate_project_name("MyApi", TargetLanguage::Elixir).is_err());
        assert!(InitEngine::validate_project_name("2api", TargetLanguage::Elixir).is_err());
    }
}
