//! Shared utilities and helpers for GraphQL code generators.

use spikard_codegen::escape::{Escaped, IdentifierKind, Language, Scope};

#[allow(dead_code)]
#[must_use]
pub fn map_graphql_type_to_language(graphql_type: &str, language: &str, is_nullable: bool) -> String {
    let base_type = match (graphql_type, language) {
        ("String", "python") => "str",
        ("String", "typescript") => "string",
        ("String", _) => "String",
        ("Int", "python") => "int",
        ("Int", "typescript") => "number",
        ("Int", "rust") => "i32",
        ("Int", _) => "int",
        ("Float", "python") => "float",
        ("Float", "typescript") => "number",
        ("Float", "rust") => "f64",
        ("Float", _) => "float",
        ("Boolean", "python") => "bool",
        ("Boolean", "typescript") => "boolean",
        ("Boolean", _) => "bool",
        ("ID", _) => "string",
        (custom, _) => custom,
    };

    if is_nullable {
        match language {
            "python" => format!("Optional[{base_type}]"),
            "typescript" => format!("{base_type} | null"),
            "rust" => format!("Option<{base_type}>"),
            "php" => format!("?{base_type}"),
            _ => base_type.to_string(),
        }
    } else {
        base_type.to_string()
    }
}

#[allow(dead_code)]
#[must_use]
pub fn generate_field_docs(field_description: &str, comment_style: &str) -> String {
    match comment_style {
        "python" => format!("    \"\"\"{field_description}\"\"\""),
        "typescript" | "javascript" => format!("  /** {field_description} */"),
        "rust" => format!("    /// {field_description}"),
        "ruby" => format!("  # {field_description}"),
        "php" => format!("    /** {field_description} */"),
        _ => format!("  // {field_description}"),
    }
}

#[allow(dead_code)]
#[must_use]
pub fn indent(code: &str, spaces: usize) -> String {
    let indent_str = " ".repeat(spaces);
    code.lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{indent_str}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A type of the schema as an identifier. It keeps its spelling, because the GraphQL libraries name
/// a type after its class, unless the language does not allow that spelling.
pub(crate) fn type_identifier(language: Language, name: &str) -> String {
    // Ruby types live in `module Types`, where a core class is no conflict, but a constant has to
    // start with a capital.
    let kind = match language {
        Language::Ruby if name.starts_with(|first: char| first.is_ascii_uppercase()) => IdentifierKind::Constant,
        Language::Ruby => return language.identifier(name, IdentifierKind::Type).to_string(),
        _ => IdentifierKind::Type,
    };
    spelled(language, name, kind)
}

/// A field, argument or enum value as an identifier. It keeps its spelling, because the GraphQL
/// libraries look it up by its name in the schema, unless it is a reserved word.
pub(crate) fn member_identifier(language: Language, name: &str) -> String {
    spelled(language, name, IdentifierKind::Variable)
}

fn spelled(language: Language, name: &str, kind: IdentifierKind) -> String {
    Scope::new(language)
        .claim_exact(name, kind)
        .unwrap_or_else(|| language.identifier(name, kind))
        .to_string()
}

/// The escaped text of a string literal without its quotes, for a line of a multi-line literal.
pub(crate) fn literal_content(literal: &Escaped) -> &str {
    literal
        .as_str()
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_default()
}

#[allow(dead_code)]
#[must_use]
pub fn format_description(description: &str, max_width: usize) -> String {
    let words: Vec<&str> = description.split_whitespace().collect();
    let mut lines = Vec::new();
    let mut current_line = String::new();
    for word in words {
        if current_line.is_empty() {
            current_line.push_str(word);
        } else if current_line.len() + 1 + word.len() <= max_width {
            current_line.push(' ');
            current_line.push_str(word);
        } else {
            lines.push(current_line);
            current_line = word.to_string();
        }
    }
    if !current_line.is_empty() {
        lines.push(current_line);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::{literal_content, member_identifier, type_identifier};
    use spikard_codegen::escape::{Language, python};

    #[test]
    fn a_name_keeps_its_spelling_unless_it_is_reserved() {
        for (language, name, expected) in [
            (Language::Python, "firstName", "firstName"),
            (Language::Python, "class", "class_"),
            (Language::Ruby, "end", "end_"),
            (Language::Rust, "type", "r#type"),
        ] {
            assert_eq!(member_identifier(language, name), expected, "{language:?} {name}");
        }
    }

    #[test]
    fn a_type_keeps_its_spelling_unless_the_language_uses_it() {
        for (language, name, expected) in [
            (Language::Python, "HTTPError", "HTTPError"),
            (Language::Python, "Enum", "Enum_"),
            (Language::TypeScript, "Error", "Error_"),
            (Language::Rust, "Option", "Option_"),
            (Language::Ruby, "Set", "Set"),
            (Language::Ruby, "END", "END_"),
            (Language::Ruby, "user", "User"),
        ] {
            assert_eq!(type_identifier(language, name), expected, "{language:?} {name}");
        }
    }

    #[test]
    fn literal_content_has_no_quotes_around_it() {
        assert_eq!(literal_content(&python::string_literal(r#"say "hi""#)), r#"say \"hi\""#);
    }
}
