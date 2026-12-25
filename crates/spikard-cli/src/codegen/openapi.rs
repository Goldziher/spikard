//! Handlers from an `OpenAPI` document.
//!
//! The front end of `spikard-codegen` parses every document. Its back ends generate the Rust, Python,
//! TypeScript and Ruby code. The PHP and Elixir generators are previews with their own document model;
//! the front end only validates the document for them and reports what they leave out.

use super::{DtoConfig, ElixirGenerator, OpenApiGenerator, PhpGenerator, PythonDtoStyle, TargetLanguage};
use anyhow::{Context, Result};
use openapiv3::{OpenAPI, ReferenceOr};
use serde_json::Value;
use spikard_codegen::backend::{Backend, Generated, Project, PythonModels};
use spikard_codegen::frontend::{Diagnostic, DiagnosticKind, Parsed, Support, openapi};
use spikard_codegen::ir::{Api, HttpMethod, MediaKind, Shape};
use std::collections::BTreeSet;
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

/// Generate server code from an `OpenAPI` schema file, as one source text.
///
/// The result has the code and a diagnostic for each construct that the code does not carry.
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or the generator fails.
pub fn generate_from_openapi(schema_path: &Path, language: TargetLanguage, dto: &DtoConfig) -> Result<Generated> {
    let (code, diagnostics) = match Generator::for_schema(schema_path, language, dto)? {
        Generator::Backend(backend, parsed) => return Ok(backend.generate(*parsed)?),
        Generator::Php(generator, diagnostics) => (generator.generate()?, diagnostics),
        Generator::Elixir(generator, diagnostics) => (generator.generate()?, diagnostics),
    };
    Ok(Generated { code, diagnostics })
}

/// Generate server code from an `OpenAPI` schema file, with the handlers of the user in a file of
/// their own.
///
/// # Errors
///
/// The same as for [`generate_from_openapi`].
pub fn generate_project_from_openapi(schema_path: &Path, language: TargetLanguage, dto: &DtoConfig) -> Result<Project> {
    let (files, diagnostics) = match Generator::for_schema(schema_path, language, dto)? {
        Generator::Backend(backend, parsed) => return Ok(backend.project(*parsed)?),
        Generator::Php(generator, diagnostics) => (generator.project()?, diagnostics),
        Generator::Elixir(generator, diagnostics) => (generator.project()?, diagnostics),
    };
    Ok(Project { files, diagnostics })
}

/// The generator of a language with the document it reads. The previews carry the diagnostics that
/// the front end has for them.
enum Generator {
    Backend(Backend, Box<Parsed>),
    Php(Box<PhpGenerator>, Vec<Diagnostic>),
    Elixir(Box<ElixirGenerator>, Vec<Diagnostic>),
}

impl Generator {
    fn for_schema(schema_path: &Path, language: TargetLanguage, dto: &DtoConfig) -> Result<Self> {
        let text = read(schema_path)?;
        let parsed = openapi::parse(&text).with_context(|| parse_failure(schema_path))?;
        let preview = |parsed: Parsed| {
            let spec = parse_document(&text).with_context(|| parse_failure(schema_path))?;
            let Parsed { api, mut diagnostics } = parsed.supported_by(&PREVIEW_SUPPORT);
            diagnostics.extend(untyped_unions(&api));
            diagnostics.extend(unchecked_credentials(&api));
            for diagnostic in skipped_path_items(&spec) {
                // The front end has already reported a reference that leaves the document.
                if !diagnostics.iter().any(|known| known.pointer == diagnostic.pointer) {
                    diagnostics.push(diagnostic);
                }
            }
            anyhow::Ok((spec, diagnostics))
        };
        let backend = match language {
            TargetLanguage::Rust => Backend::Rust,
            TargetLanguage::Python => Backend::Python(python_models(dto)),
            TargetLanguage::TypeScript => Backend::TypeScript,
            TargetLanguage::Ruby => Backend::Ruby,
            TargetLanguage::Php => {
                let (spec, mut diagnostics) = preview(parsed)?;
                let generator = PhpGenerator::new(spec, dto.php);
                for diagnostic in generator.unsupported() {
                    if !diagnostics.iter().any(|known| known.pointer == diagnostic.pointer) {
                        diagnostics.push(diagnostic);
                    }
                }
                return Ok(Self::Php(Box::new(generator), diagnostics));
            }
            TargetLanguage::Elixir => {
                let (spec, mut diagnostics) = preview(parsed)?;
                let generator = ElixirGenerator::new(spec, dto.elixir);
                diagnostics.extend(generator.unsupported_parameters()?);
                return Ok(Self::Elixir(Box::new(generator), diagnostics));
            }
        };
        Ok(Self::Backend(backend, Box::new(parsed)))
    }
}

pub(super) const fn python_models(dto: &DtoConfig) -> PythonModels {
    match dto.python {
        PythonDtoStyle::Dataclass => PythonModels::Dataclass,
        PythonDtoStyle::Msgspec => PythonModels::Msgspec,
    }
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
    serde_json::from_str(text)
        .or_else(|_| serde_saphyr::from_str(text))
        .or_else(|error| without_mutual_tls(text).ok_or(error))
        .context("Failed to parse as JSON or YAML")
}

/// The document without its mutual TLS schemes, which `openapiv3` rejects because `OpenAPI` 3.0 has none.
/// `None` if they are not the reason that the document does not parse.
fn without_mutual_tls(text: &str) -> Option<OpenAPI> {
    let mut document: Value = serde_json::from_str(text)
        .or_else(|_| serde_saphyr::from_str(text))
        .ok()?;
    let schemes = document.pointer_mut("/components/securitySchemes")?.as_object_mut()?;
    let declared = schemes.len();
    schemes.retain(|_, scheme| scheme["type"] != "mutualTLS");
    if schemes.len() == declared {
        return None;
    }
    serde_json::from_value(document).ok()
}

/// The preview generators have no type for a union.
fn untyped_unions(api: &Api) -> impl Iterator<Item = Diagnostic> {
    api.types
        .values()
        .filter(|definition| matches!(definition.shape, Shape::Union { .. }))
        .map(|definition| Diagnostic {
            kind: DiagnosticKind::Unsupported,
            pointer: definition.pointer.clone(),
            message: format!("the union `{}` accepts any value", definition.name),
        })
}

/// The preview generators write no authentication.
fn unchecked_credentials(api: &Api) -> impl Iterator<Item = Diagnostic> {
    api.operations.iter().filter_map(|operation| {
        let schemes: BTreeSet<_> = operation
            .security
            .iter()
            .flat_map(|requirement| &requirement.schemes)
            .map(|scheme| format!("`{}`", scheme.scheme))
            .collect();
        (!schemes.is_empty()).then(|| Diagnostic {
            kind: DiagnosticKind::Unsupported,
            pointer: operation.pointer.clone(),
            message: format!(
                "the generated code does not check credentials: {}",
                schemes.into_iter().collect::<Vec<_>>().join(", ")
            ),
        })
    })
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
