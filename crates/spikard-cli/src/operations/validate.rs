//! Validation of every kind of schema.
//!
//! A schema is valid if and only if the generators accept it, so validation renders the code and throws it
//! away. Nothing is written.

use super::error::{ErrorCode, OperationError};
use super::generate::{SpecSource, render_spec};
use super::locate::{SpecLocation, locate};
use super::options::{Language, SpecInput, SqlDialect};
use super::plan::input;
use super::spec;
use crate::workspace::{ProjectPath, Workspace};
use clap::Args;
use serde::{Deserialize, Serialize};
use spikard_codegen::frontend::Diagnostic;
use std::path::{Path, PathBuf};

/// Check whether code can be generated from a schema, and write nothing.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ValidateRequest {
    /// Kind of the schema
    #[arg(value_enum)]
    pub kind: SpecInput,

    /// Path to the schema file; for `sql`, to a file or directory with annotated queries
    #[cfg_attr(feature = "mcp", schemars(example = &"api/openapi.yaml"))]
    pub spec: ProjectPath,

    /// Check the generator of this language only (default: those of every language that has one
    /// for the kind)
    #[arg(long = "lang", short = 'l', value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,

    /// Path to schema DDL, a file or a directory. For `sql` only, where at least one is required
    #[arg(long)]
    #[serde(default)]
    #[cfg_attr(feature = "mcp", schemars(example = ["sql/schema.sql"]))]
    pub schema: Vec<ProjectPath>,

    /// SQL dialect of the DDL and the queries. For `sql` only (default: `postgresql`)
    #[arg(long, value_enum)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialect: Option<SqlDialect>,

    /// Additional directory used to resolve imported .proto files. For `protobuf` only
    #[arg(long)]
    #[serde(default)]
    #[cfg_attr(feature = "mcp", schemars(example = ["proto/include"]))]
    pub include: Vec<ProjectPath>,
}

/// Result of a validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ValidationResult {
    /// Kind of the schema
    pub kind: SpecInput,
    /// Absolute path of the schema
    pub path: PathBuf,
    /// Whether code can be generated for every checked language, which is so if no diagnostic is an error
    pub valid: bool,
    /// Version of the specification that the document names, if its kind has such a field and it is there
    pub spec_version: Option<String>,
    /// Languages whose generators were checked
    pub languages: Vec<Language>,
    /// What is wrong with the schema, errors first
    pub diagnostics: Vec<SpecDiagnostic>,
}

/// One finding in a schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct SpecDiagnostic {
    /// How much it matters: `error` means that no code can be generated, `warning` that the generated code
    /// leaves something out
    pub severity: Severity,
    /// What is wrong
    pub message: String,
    /// Where it is
    pub location: SpecLocation,
    /// Languages whose generated code is affected
    pub languages: Vec<Language>,
}

/// How much a diagnostic matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    /// Spelling of the severity in results.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

impl ValidationResult {
    /// Number of diagnostics that are errors.
    #[must_use]
    pub fn errors(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .count()
    }
}

/// Check whether code can be generated from a schema.
///
/// # Errors
///
/// Returns an error if the schema cannot be read or an option does not belong to its kind. A schema that is
/// not valid is a result.
pub fn validate(workspace: &Workspace, request: &ValidateRequest) -> Result<ValidationResult, OperationError> {
    let kind = request.kind;
    let path = input(workspace, &request.spec)?;
    for other in request.schema.iter().chain(&request.include) {
        workspace.resolve(other)?;
    }
    check_options(request)?;
    // The queries may be a directory, and carry no version.
    let text = if kind == SpecInput::Sql {
        String::new()
    } else {
        spec::read(&path)?
    };
    let source = SpecSource {
        schema: request.spec.clone(),
        tables: request.schema.clone(),
        dialect: request.dialect.unwrap_or_default(),
        include: request.include.clone(),
    };
    let languages = request
        .language
        .map_or_else(|| kind.languages().to_vec(), |language| vec![language]);

    let mut diagnostics: Vec<SpecDiagnostic> = Vec::new();
    let mut warnings: Vec<SpecDiagnostic> = Vec::new();
    for language in &languages {
        let error = match render_spec(workspace, kind, &source, *language, &".".into()) {
            Ok((_, unsupported)) => {
                for diagnostic in unsupported {
                    warn(&mut warnings, &path, *language, diagnostic);
                }
                continue;
            }
            Err(error) => error,
        };
        let code = error.code();
        let error = match error {
            OperationError::InvalidInput { error, .. } if code == ErrorCode::InvalidInput => error,
            // A missing file and a refused path are failures of the request, not of the schema.
            other => return Err(other),
        };
        let message = message(&error, *language);
        if let Some(known) = diagnostics.iter_mut().find(|known| known.message == message) {
            known.languages.push(*language);
        } else {
            diagnostics.push(SpecDiagnostic {
                severity: Severity::Error,
                message,
                location: locate(workspace, kind, &source, &path, &text, &error),
                languages: vec![*language],
            });
        }
    }
    let valid = diagnostics.is_empty();
    diagnostics.extend(warnings);
    Ok(ValidationResult {
        kind,
        path,
        valid,
        spec_version: spec::version(kind, &text),
        languages,
        diagnostics,
    })
}

fn check_options(request: &ValidateRequest) -> Result<(), OperationError> {
    let kind = request.kind;
    for (option, is_set, owner) in [
        ("schema", !request.schema.is_empty(), SpecInput::Sql),
        ("dialect", request.dialect.is_some(), SpecInput::Sql),
        ("include", !request.include.is_empty(), SpecInput::Protobuf),
    ] {
        if is_set && kind != owner {
            return Err(OperationError::OptionOfAnotherKind { option, owner, kind });
        }
    }
    Ok(())
}

/// The causes in one line. The name of the language is left out, so that the same finding of several
/// generators is one diagnostic.
fn message(error: &anyhow::Error, language: Language) -> String {
    // The first message only says that the generation failed.
    let skipped = usize::from(error.chain().count() > 1);
    let causes: Vec<String> = error.chain().skip(skipped).map(ToString::to_string).collect();
    causes.join(": ").replace(&format!(" for {language} "), " for ")
}

/// Add what the code for `language` leaves out or takes differently, although the generator accepts the
/// document. The same finding of several generators is one diagnostic.
fn warn(warnings: &mut Vec<SpecDiagnostic>, path: &Path, language: Language, diagnostic: Diagnostic) {
    let Diagnostic { pointer, message, .. } = diagnostic;
    let location = SpecLocation::at_pointer(path, pointer);
    if let Some(known) = warnings
        .iter_mut()
        .find(|known| known.message == message && known.location == location)
    {
        known.languages.push(language);
    } else {
        warnings.push(SpecDiagnostic {
            severity: Severity::Warning,
            message,
            location,
            languages: vec![language],
        });
    }
}
