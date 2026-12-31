//! The registry of problem codes in the Tier 1 packages.
//!
//! Every file is rendered from [`ProblemCode::iter`], the iterator that the error reference is rendered
//! from. A test compares the committed files with that rendering, so a code that is in the core and not
//! in a package, or the reverse, fails it.

use alef::core::backend::GeneratedFile;
use anyhow::Result;
use minijinja::syntax::SyntaxConfig;
use minijinja::value::Serde;
use minijinja::{Environment, context};
use serde::Serialize;
use spikard_core::ProblemCode;
use std::path::PathBuf;

/// (path from the workspace root, template) of the Python module.
const PYTHON_FILES: &[(&str, &str)] = &[(
    "packages/python/spikard/problem_codes.py",
    include_str!("../templates/pyo3/problem_codes.py.jinja"),
)];

/// (path from the workspace root, template) of the Ruby module and its signatures.
const RUBY_FILES: &[(&str, &str)] = &[
    (
        "packages/ruby/lib/spikard/problem_codes.rb",
        include_str!("../templates/magnus/problem_codes.rb.jinja"),
    ),
    (
        "packages/ruby/sig/problem_codes.rbs",
        include_str!("../templates/magnus/problem_codes.rbs.jinja"),
    ),
];

/// (path from the workspace root, template) of the Node module and its declarations.
const NODE_FILES: &[(&str, &str)] = &[
    (
        "crates/spikard-node/problem-code.cjs",
        include_str!("../templates/napi/problem-code.cjs.jinja"),
    ),
    (
        "crates/spikard-node/problem-code.d.ts",
        include_str!("../templates/napi/problem-code.d.ts.jinja"),
    ),
];

/// One registered code, as the templates read it.
#[derive(Serialize)]
struct Code {
    /// The name of a constant, for example `VALIDATION_ERROR`.
    constant: String,
    /// The name of the Rust variant, for example `ValidationError`.
    variant: String,
    value: &'static str,
    status: u16,
    type_uri: String,
    description: &'static str,
}

fn codes() -> Vec<Code> {
    ProblemCode::iter()
        .map(|code| Code {
            constant: code.as_str().to_uppercase(),
            variant: format!("{code:?}"),
            value: code.as_str(),
            status: code.status().as_u16(),
            type_uri: code.type_uri(),
            description: code.description(),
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
    let codes = codes();
    templates
        .iter()
        .map(|&(path, template)| -> Result<GeneratedFile> {
            Ok(GeneratedFile {
                path: PathBuf::from(path),
                content: env.render_str(template, context! { codes => Serde(&codes) })?,
                generated_header: true,
            })
        })
        .collect()
}

/// The `ProblemCode` string enum of the Python package.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn python() -> Result<Vec<GeneratedFile>> {
    render(PYTHON_FILES)
}

/// The `Spikard::ProblemCode` module of constants and its RBS signatures.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn ruby() -> Result<Vec<GeneratedFile>> {
    render(RUBY_FILES)
}

/// The `ProblemCode` constant object and string union of the Node package.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn node() -> Result<Vec<GeneratedFile>> {
    render(NODE_FILES)
}

#[cfg(test)]
mod tests {
    use super::{node, python, ruby};
    use alef::core::backend::GeneratedFile;
    use spikard_core::ProblemCode;
    use std::fs;
    use std::path::Path;

    fn rendered() -> Vec<GeneratedFile> {
        [python(), ruby(), node()]
            .into_iter()
            .flat_map(Result::unwrap)
            .collect()
    }

    /// The text without what a formatter or alef's header can change: comment lines, layout outside
    /// string literals, the kind of quote and trailing commas.
    fn normalized(source: &str) -> String {
        let mut text = String::new();
        let mut in_string = false;
        for line in source.lines().map(str::trim_start) {
            if line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            for character in line.chars() {
                match character {
                    '\'' | '"' => {
                        in_string = !in_string;
                        text.push('"');
                    }
                    _ if in_string || !character.is_whitespace() => text.push(character),
                    _ => {}
                }
            }
        }
        for closer in ["}", "]", ")"] {
            text = text.replace(&format!(",{closer}"), closer);
        }
        text
    }

    #[test]
    fn the_committed_packages_hold_exactly_the_codes_of_the_core() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let files = rendered();
        assert_eq!(files.len(), 5);
        for file in files {
            let path = root.join(&file.path);
            let committed = fs::read_to_string(&path).unwrap_or_else(|error| {
                panic!("cannot read {}: {error}; run `mise run alef:generate`", path.display())
            });
            assert_eq!(
                normalized(&committed),
                normalized(&file.content),
                "{} differs from ProblemCode; run `mise run alef:generate`",
                file.path.display()
            );
        }
    }

    #[test]
    fn every_rendered_file_names_every_code() {
        for file in rendered() {
            // The RBS signatures name the constants, not their values.
            let signatures = file.path.extension().is_some_and(|extension| extension == "rbs");
            for code in ProblemCode::iter() {
                let needle = if signatures {
                    format!(" {}: String\n", code.as_str().to_uppercase())
                } else {
                    format!("\"{}\"", code.as_str())
                };
                assert!(file.content.contains(&needle), "{}: {needle}", file.path.display());
            }
        }
    }

    #[test]
    fn the_comparison_ignores_layout_but_not_a_code() {
        let expected = "A = {\n  \"not_found\",\n  \"conflict\",\n}\n";
        assert_eq!(
            normalized("# header\nA = {'not_found', 'conflict'}\n"),
            normalized(expected)
        );
        assert_ne!(normalized("A = {\"not_found\"}\n"), normalized(expected));
        assert_ne!(
            normalized("A = {\"not_found \", \"conflict\"}\n"),
            normalized(expected)
        );
        assert_ne!(
            normalized("A = {\"not_found\", \"conflict\", \"gone\"}\n"),
            normalized(expected)
        );
    }
}
