//! Handlers from an `OpenAPI` document.
//!
//! The front end of `spikard-codegen` parses every document. Its back ends generate the Rust, Python,
//! TypeScript and Ruby code. The PHP and Elixir generators are previews with their own document model;
//! the front end only validates the document for them and reports what they leave out.

use super::{DtoConfig, ElixirGenerator, OpenApiGenerator, PhpGenerator, PythonDtoStyle, TargetLanguage};
use anyhow::{Context, Result};
use openapiv3::{OpenAPI, ReferenceOr};
use spikard_codegen::backend::{Backend, Generated, PythonModels};
use spikard_codegen::frontend::{Diagnostic, DiagnosticKind, Support, openapi};
use spikard_codegen::ir::{HttpMethod, MediaKind};
use std::path::Path;

/// What the PHP and Elixir generators read.
const PREVIEW_SUPPORT: Support = Support {
    methods: &[
        HttpMethod::Get,
        HttpMethod::Put,
        HttpMethod::Post,
        HttpMethod::Delete,
        HttpMethod::Patch,
    ],
    request_bodies: &[MediaKind::Json],
    response_bodies: &[MediaKind::Json],
};

/// Generate server code from an `OpenAPI` schema file.
///
/// The result has the code and a diagnostic for each construct that the code does not carry.
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or the generator fails.
pub fn generate_from_openapi(schema_path: &Path, language: TargetLanguage, dto: &DtoConfig) -> Result<Generated> {
    let text = read(schema_path)?;
    let parsed = openapi::parse(&text).with_context(|| parse_failure(schema_path))?;

    let backend = match language {
        TargetLanguage::Rust => Backend::Rust,
        TargetLanguage::Python => Backend::Python(match dto.python {
            PythonDtoStyle::Dataclass => PythonModels::Dataclass,
            PythonDtoStyle::Msgspec => PythonModels::Msgspec,
        }),
        TargetLanguage::TypeScript => Backend::TypeScript,
        TargetLanguage::Ruby => Backend::Ruby,
        TargetLanguage::Php | TargetLanguage::Elixir => {
            let spec = parse_document(&text).with_context(|| parse_failure(schema_path))?;
            let mut diagnostics = parsed.supported_by(&PREVIEW_SUPPORT).diagnostics;
            for diagnostic in skipped_path_items(&spec) {
                // The front end has already reported a reference that leaves the document.
                if !diagnostics.iter().any(|known| known.pointer == diagnostic.pointer) {
                    diagnostics.push(diagnostic);
                }
            }
            let code = if language == TargetLanguage::Php {
                PhpGenerator::new(spec, dto.php).generate()?
            } else {
                ElixirGenerator::new(spec, dto.elixir).generate()?
            };
            return Ok(Generated { code, diagnostics });
        }
    };
    Ok(backend.generate(parsed)?)
}

/// Parse an `OpenAPI` schema from a file (JSON or YAML)
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_openapi_schema(path: &Path) -> Result<OpenAPI> {
    parse_document(&read(path)?).with_context(|| parse_failure(path))
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).with_context(|| format!("Failed to read OpenAPI schema from {}", path.display()))
}

fn parse_failure(path: &Path) -> String {
    format!("Failed to parse OpenAPI schema from {}", path.display())
}

fn parse_document(text: &str) -> Result<OpenAPI> {
    serde_json::from_str(text).or_else(|_| serde_saphyr::from_str(text).context("Failed to parse as JSON or YAML"))
}

/// The preview generators do not follow a `$ref` in the place of a path item.
fn skipped_path_items(spec: &OpenAPI) -> impl Iterator<Item = Diagnostic> {
    spec.paths.paths.iter().filter_map(|(path, item)| match item {
        ReferenceOr::Reference { reference } => Some(Diagnostic {
            kind: DiagnosticKind::Unsupported,
            pointer: format!("/paths/{}", path.replace('~', "~0").replace('/', "~1")),
            message: format!("no code is generated for the path item `{reference}`"),
        }),
        ReferenceOr::Item(_) => None,
    })
}
