//! The problem that a status alone stands for, for host languages that build a problem document, and the
//! exception that a Python, Ruby or Node handler raises to answer with one.
//!
//! Status, code, title and type URI come from [`ProblemCode`]. A binding uses `about:blank` for a status
//! without a general code.

use alef::core::backend::GeneratedFile;
use anyhow::Result;
use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, Value, context};
use spikard_core::ProblemCode;
use std::path::PathBuf;

/// The media type of a problem document, in the spelling of the core.
pub const PROBLEM_CONTENT_TYPE: &str = "application/problem+json; charset=utf-8";

/// The general code of each status that Spikard answers with, in ascending order of status.
///
/// A status can have several codes, so the general one is chosen here.
const GENERAL_CODES: [ProblemCode; 15] = [
    ProblemCode::BadRequest,
    ProblemCode::Unauthorized,
    ProblemCode::Forbidden,
    ProblemCode::NotFound,
    ProblemCode::MethodNotAllowed,
    ProblemCode::RequestTimeout,
    ProblemCode::Conflict,
    ProblemCode::PayloadTooLarge,
    ProblemCode::UnsupportedMediaType,
    ProblemCode::ValidationError,
    ProblemCode::RateLimited,
    ProblemCode::HeadersTooLarge,
    ProblemCode::InternalServerError,
    ProblemCode::ServiceUnavailable,
    ProblemCode::GatewayTimeout,
];

/// (path from the workspace root, template) of the Python exception.
const PYTHON_FILES: &[(&str, &str)] = &[(
    "packages/python/spikard/http_error.py",
    include_str!("../templates/pyo3/http_error.py.jinja"),
)];

/// (path from the workspace root, template) of the Ruby exception and its signatures.
const RUBY_FILES: &[(&str, &str)] = &[
    (
        "packages/ruby/lib/spikard/http_error.rb",
        include_str!("../templates/magnus/http_error.rb.jinja"),
    ),
    (
        "packages/ruby/sig/http_error.rbs",
        include_str!("../templates/magnus/http_error.rbs.jinja"),
    ),
];

/// (path from the workspace root, template) of the Node exception and its declarations.
const NODE_FILES: &[(&str, &str)] = &[
    (
        "crates/spikard-node/http-error.cjs",
        include_str!("../templates/napi/http-error.cjs.jinja"),
    ),
    (
        "crates/spikard-node/http-error.d.ts",
        include_str!("../templates/napi/http-error.d.ts.jinja"),
    ),
];

/// The table as template values with the keys `status`, `code`, `type_uri` and `title`.
#[must_use]
pub fn template_values() -> Vec<Value> {
    GENERAL_CODES
        .iter()
        .map(|&code| {
            context! {
                status => code.status().as_u16(),
                code => code.as_str(),
                title => code.title(),
                type_uri => code.type_uri(),
            }
        })
        .collect()
}

fn render(templates: &[(&str, &str)]) -> Result<Vec<GeneratedFile>> {
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    templates
        .iter()
        .map(|&(path, template)| -> Result<GeneratedFile> {
            Ok(GeneratedFile {
                path: PathBuf::from(path),
                content: env.render_str(
                    template,
                    context! {
                        problems => template_values(),
                        problem_content_type => PROBLEM_CONTENT_TYPE,
                    },
                )?,
                generated_header: true,
            })
        })
        .collect()
}

/// The `HTTPError` exception of the Python package.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn python() -> Result<Vec<GeneratedFile>> {
    render(PYTHON_FILES)
}

/// The `Spikard::HTTPError` exception and its RBS signatures.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn ruby() -> Result<Vec<GeneratedFile>> {
    render(RUBY_FILES)
}

/// The `HttpError` class of the Node package and its declarations.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn node() -> Result<Vec<GeneratedFile>> {
    render(NODE_FILES)
}

#[cfg(test)]
mod tests {
    use super::{GENERAL_CODES, node, python, ruby, template_values};

    #[test]
    fn statuses_are_distinct_errors_in_ascending_order() {
        assert!(GENERAL_CODES.windows(2).all(|pair| pair[0].status() < pair[1].status()));
        assert!(
            GENERAL_CODES
                .iter()
                .all(|code| (400..600).contains(&code.status().as_u16()))
        );
    }

    #[test]
    fn the_type_uri_ends_with_the_code_in_kebab_case() {
        let not_found = &template_values()[3];
        let uri = not_found.get_attr("type_uri").unwrap().to_string();
        assert_eq!(uri, "https://goldziher.github.io/spikard/errors/not-found");
    }

    #[test]
    fn every_host_exception_renders_without_a_template_tag() {
        for files in [python(), ruby(), node()] {
            for file in files.unwrap() {
                assert!(!file.content.contains("{%"), "{}", file.path.display());
                assert!(!file.content.contains("{{ "), "{}", file.path.display());
            }
        }
    }
}
