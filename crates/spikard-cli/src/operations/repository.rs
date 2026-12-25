//! Generators that only the repository of Spikard uses. No command of `spikard` and no MCP tool runs them:
//! [`crate::repository_tools`] does.

use super::error::OperationError;
use super::generate::{GenerateOptions, finish, into_files, language, output_file, render};
use super::options::Language;
use super::plan::{self, GenerationResult, WriteOptions, input};
use crate::codegen::{CodegenRequest, CodegenTargetKind, PhpDtoGenerator, RenderedFile, SchemaKind};
use crate::workspace::{ProjectPath, Workspace};
use anyhow::Context;
use clap::Args;

/// Generate test fixtures from the messages of an `AsyncAPI` schema.
#[derive(Debug, Clone, Args)]
pub struct AsyncapiFixturesRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: ProjectPath,

    #[command(flatten)]
    pub output: OutputOptions,
}

/// Generate a test application from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args)]
pub struct AsyncapiTestAppRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: ProjectPath,

    /// Print the code instead of writing it to a file. Not together with a directory
    #[arg(long, conflicts_with_all = ["out", "output"])]
    pub stdout: bool,

    #[command(flatten)]
    pub options: GenerateOptions,
}

/// Generate the fixtures and the test applications of every language from an `AsyncAPI` schema.
#[derive(Debug, Clone, Args)]
pub struct AsyncapiBundleRequest {
    /// Path to the `AsyncAPI` schema file (JSON or YAML)
    pub schema: ProjectPath,

    #[command(flatten)]
    pub output: OutputOptions,
}

/// Generate the PHP DTO classes (Request and Response) for Spikard integration.
#[derive(Debug, Clone, Args)]
pub struct PhpDtoRequest {
    #[command(flatten)]
    pub output: OutputOptions,
}

/// Where a generator writes that has several files.
#[derive(Debug, Clone, Args)]
#[allow(clippy::struct_excessive_bools, reason = "each flag is one independent option")]
pub struct OutputOptions {
    /// Directory to write to, created if missing
    #[arg(long, value_name = "DIRECTORY")]
    pub out: ProjectPath,

    /// Report what would be written and write nothing
    #[arg(long)]
    pub dry_run: bool,

    /// Compare the generated files with those on disk and write nothing. Fails if a run would change a file
    #[arg(long)]
    pub check: bool,

    /// Print what a run would change as a unified diff, for `patch -p1` in the project root, and write nothing
    #[arg(long)]
    pub diff: bool,

    /// Replace existing files that Spikard did not generate
    #[arg(long)]
    pub force: bool,
}

impl OutputOptions {
    const fn write(&self) -> Result<WriteOptions, OperationError> {
        WriteOptions::new(self.dry_run, self.force).comparing(self.check, self.diff)
    }
}

pub fn asyncapi_fixtures(
    workspace: &Workspace,
    request: &AsyncapiFixturesRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncFixtures {
                output: workspace.resolve(&request.output.out)?,
            },
            dto: None,
        },
        "Failed to generate fixtures from AsyncAPI schema",
    )?;
    let (files, _) = into_files(rendered)?;
    plan::generate(workspace, files, request.output.write()?)
}

pub fn asyncapi_test_app(
    workspace: &Workspace,
    request: &AsyncapiTestAppRequest,
) -> Result<GenerationResult, OperationError> {
    let language = language(workspace, &request.options)?;
    let rendered = render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncTestApp {
                language: language.into(),
                output: output_file(workspace, &request.options, "asyncapi_test_app", language)?,
            },
            dto: None,
        },
        "Failed to generate a test application from AsyncAPI schema",
    )?;
    finish(workspace, rendered, request.stdout, &request.options)
}

pub fn asyncapi_bundle(
    workspace: &Workspace,
    request: &AsyncapiBundleRequest,
) -> Result<GenerationResult, OperationError> {
    let rendered = render(
        workspace,
        &CodegenRequest {
            schema_path: input(workspace, &request.schema)?,
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncAll {
                output: workspace.resolve(&request.output.out)?,
            },
            dto: None,
        },
        "Failed to generate assets from AsyncAPI schema",
    )?;
    let (files, _) = into_files(rendered)?;
    plan::generate(workspace, files, request.output.write()?)
}

pub fn php_dto(workspace: &Workspace, request: &PhpDtoRequest) -> Result<GenerationResult, OperationError> {
    let output = workspace.resolve(&request.output.out)?;
    let files = PhpDtoGenerator::new()
        .generate_all()
        .context("Failed to generate PHP DTOs")?
        .into_iter()
        .map(|(filename, code)| {
            let description = format!("PHP DTO class {filename}");
            RenderedFile::generated(output.join(filename), description, Language::Php.into(), &code)
        })
        .collect();
    plan::generate(workspace, files, request.output.write()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::FileAction;
    use tempfile::tempdir;

    fn php_dto_in(workspace: &Workspace, dry_run: bool) -> GenerationResult {
        let output = OutputOptions {
            out: "dto".into(),
            dry_run,
            check: false,
            diff: false,
            force: false,
        };
        php_dto(workspace, &PhpDtoRequest { output }).expect("generate")
    }

    #[test]
    fn php_dto_files_are_reported_in_order() {
        let directory = tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");

        let plan = php_dto_in(&workspace, true);
        assert!(plan.dry_run);
        assert!(plan.files.iter().all(|file| file.action == FileAction::Create));
        assert!(!workspace.root().join("dto").exists());

        let paths: Vec<_> = php_dto_in(&workspace, false)
            .files
            .into_iter()
            .map(|file| file.path)
            .collect();
        assert_eq!(
            paths,
            [
                workspace.root().join("dto/Request.php"),
                workspace.root().join("dto/Response.php")
            ]
        );
        assert!(paths.iter().all(|path| path.is_file()));
    }
}
