//! Typed native errors in the Go binding.
//!
//! alef's `lastError` returns every native error as the error type with the most fields, so
//! `errors.As` finds a `*GraphQLError` in a failed bind and never an `*AppError` or a
//! `*SchemaError`. This module makes `lastError` hand its record to a function that picks the type
//! from the variant.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use alef::core::ir::{ApiSurface, ErrorDef};
use anyhow::{Context as _, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

const BINDING: &str = "packages/go/binding.go";

/// The error type whose fields hold everything the C ABI records.
const RECORD: &str = "GraphQLError";

const RETURN_RECORD: &str = "\t\t\te.Message = \"native error\"\n\t\t}\n\t}\n\treturn e\n}\n";
const RETURN_TYPED: &str = "\t\t\te.Message = \"native error\"\n\t\t}\n\t}\n\treturn typedError(e)\n}\n";

/// Rewrite `lastError` in `binding.go`. Does nothing for a surface without the record type.
///
/// # Errors
///
/// Returns an error if `binding.go` does not have the text of the alef release this was written for.
pub fn transform(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    let Some(record) = api.errors.iter().find(|error| error.name == RECORD) else {
        return Ok(());
    };
    let path = Path::new(BINDING);
    let source = files
        .iter()
        .find(|file| file.path == path)
        .with_context(|| format!("{BINDING}: not among the generated files"))?
        .content
        .clone();
    let others: Vec<&ErrorDef> = api
        .errors
        .iter()
        .filter(|error| error.name != RECORD && !error.binding_excluded)
        .collect();

    replace_exactly(files, path, RETURN_RECORD, RETURN_TYPED, 1)?;
    replace_exactly(
        files,
        path,
        "// Typed core errors come back as *GraphQLError: errors.As recovers the structured fields and\n",
        "// Each core error comes back as its own type: errors.As recovers the structured fields and\n",
        1,
    )?;
    for error in &others {
        let name = &error.name;
        replace_exactly(
            files,
            path,
            &format!("type {name} struct {{\n\tCode    string\n\tMessage string\n}}\n"),
            &format!("type {name} struct {{\n\tCode    string\n\tMessage string\n\n\tsentinel error\n}}\n"),
            1,
        )?;
        let method = format!("func (e *{name}) Error() string {{ return e.Message }}\n");
        replace_exactly(
            files,
            path,
            &method,
            &format!(
                "{method}\n// Unwrap returns the sentinel error of the failing variant, for errors.Is.\n\
                 func (e *{name}) Unwrap() error {{ return e.sentinel }}\n"
            ),
            1,
        )?;
    }
    let anchor = "// wrapLastError is lastError for a native call";
    let added = format!("{}{anchor}", typed_error(record, &others, &source));
    replace_exactly(files, path, anchor, &added, 1)
}

/// Render `NativeError` and `typedError`.
fn typed_error(record: &ErrorDef, others: &[&ErrorDef], source: &str) -> String {
    let mut variants: BTreeMap<&str, &ErrorDef> = BTreeMap::new();
    for &error in others {
        for variant in &error.variants {
            variants.entry(&variant.name).or_insert(error);
        }
    }
    let mut cases = String::new();
    for (variant, error) in variants {
        let name = &error.name;
        // The library sets the status of the record type's variants only, which tells apart two
        // variants with one name.
        let guard = if record.variants.iter().any(|own| own.name == variant) {
            " && e.StatusCode == 0"
        } else {
            ""
        };
        let sentinel = sentinel(name, variant, source);
        let _ = write!(
            cases,
            "\tcase e.Code == \"{variant}\"{guard}:\n\
             \t\treturn &{name}{{Code: e.Code, Message: e.Message, sentinel: {sentinel}}}\n"
        );
    }
    format!(
        "// NativeError is an error of the native layer itself, such as an invalid handle or an argument it\n\
         // cannot convert. Code is the decimal SpikardErrorCode.\n\
         type NativeError struct {{\n\tCode    string\n\tMessage string\n}}\n\n\
         // Error returns the message reported by the native layer.\n\
         func (e *NativeError) Error() string {{ return e.Message }}\n\n\
         // typedError turns the record of the last error into the type of the error it came from.\n\
         func typedError(e *{RECORD}) error {{\n\
         \tswitch {{\n\
         \tcase e.Code[0] >= '0' && e.Code[0] <= '9':\n\
         \t\treturn &NativeError{{Code: e.Code, Message: e.Message}}\n\
         {cases}\
         \tdefault:\n\t\treturn e\n\t}}\n}}\n\n"
    )
}

/// The sentinel that alef declared for a variant, or `nil`.
fn sentinel(error: &str, variant: &str, source: &str) -> String {
    let stem = error.strip_suffix("Error").unwrap_or(error);
    [format!("Err{stem}{variant}"), format!("Err{variant}")]
        .into_iter()
        .find(|name| source.contains(&format!("\t{name} = errors.New(")))
        .unwrap_or_else(|| "nil".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{BINDING, transform};
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::{ApiSurface, ErrorDef, ErrorVariant, VersionAnnotation};
    use std::path::PathBuf;

    const BINDING_GO: &str = "\
// Typed core errors come back as *GraphQLError: errors.As recovers the structured fields and
// errors.Is matches the variant's sentinel error.
func lastError() error {
\tif e.Message == \"\" {
\t\tif e.sentinel != nil {
\t\t\te.Message = e.sentinel.Error()
\t\t} else {
\t\t\te.Message = \"native error\"
\t\t}
\t}
\treturn e
}

// wrapLastError is lastError for a native call that failed before any Go-side context exists, such
var (
\t// ErrServer is returned when serving failed.
\tErrServer = errors.New(\"server\")
\tErrSchemaDepth = errors.New(\"depth\")
)

type AppError struct {
\tCode    string
\tMessage string
}

func (e *AppError) Error() string { return e.Message }

type SchemaError struct {
\tCode    string
\tMessage string
}

func (e *SchemaError) Error() string { return e.Message }
";

    fn error(name: &str, variants: &[&str]) -> ErrorDef {
        ErrorDef {
            exception_base: None,
            name: name.to_owned(),
            rust_path: String::new(),
            original_rust_path: String::new(),
            variants: variants
                .iter()
                .map(|&variant| ErrorVariant {
                    name: variant.to_owned(),
                    ..ErrorVariant::default()
                })
                .collect(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: VersionAnnotation::default(),
        }
    }

    fn surface() -> ApiSurface {
        ApiSurface {
            errors: vec![
                error("AppError", &["Server", "Odd"]),
                error("SchemaError", &["Depth"]),
                error("GraphQLError", &["NotFound", "Depth"]),
            ],
            ..ApiSurface::default()
        }
    }

    fn binding(content: &str) -> [GeneratedFile; 1] {
        [GeneratedFile {
            path: PathBuf::from(BINDING),
            content: content.to_owned(),
            generated_header: true,
        }]
    }

    #[test]
    fn each_variant_becomes_the_error_it_came_from() {
        let mut files = binding(BINDING_GO);
        transform(&surface(), &mut files).unwrap();
        let content = &files[0].content;
        for expected in [
            "\treturn typedError(e)\n}\n",
            "\tcase e.Code == \"Server\":\n\t\treturn &AppError{Code: e.Code, Message: e.Message, sentinel: ErrServer}\n",
            "\tcase e.Code == \"Odd\":\n\t\treturn &AppError{Code: e.Code, Message: e.Message, sentinel: nil}\n",
            "\tcase e.Code == \"Depth\" && e.StatusCode == 0:\n\
             \t\treturn &SchemaError{Code: e.Code, Message: e.Message, sentinel: ErrSchemaDepth}\n",
            "func (e *SchemaError) Unwrap() error { return e.sentinel }\n",
        ] {
            assert!(content.contains(expected), "{expected}\n{content}");
        }
        assert!(!content.contains("\"NotFound\""), "the record keeps its own variants");
    }

    #[test]
    fn a_changed_alef_template_is_an_error() {
        let mut files = binding(&BINDING_GO.replace("\treturn e\n", "\treturn e.typed()\n"));
        assert!(transform(&surface(), &mut files).is_err());
    }

    #[test]
    fn a_surface_without_the_record_is_left_alone() {
        let mut files = binding(BINDING_GO);
        transform(&ApiSurface::default(), &mut files).unwrap();
        assert_eq!(files[0].content, BINDING_GO);
    }
}
