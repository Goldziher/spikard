//! Pieces of Python and TypeScript source that the generators outside `spikard-codegen` share.

use spikard_codegen::escape::{Language, typescript};

pub(crate) const fn python_bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// `name` as a key in an object literal. `__proto__` is computed because it would set the prototype.
pub(crate) fn typescript_object_key(name: &str) -> String {
    match Language::TypeScript.word(name) {
        Some(word) if name != "__proto__" => word.to_string(),
        _ => format!("[{}]", typescript::string_literal(name)),
    }
}

/// `text` as a GraphQL string value in double quotes, whose escapes are those of JSON.
pub(crate) fn graphql_string(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

#[cfg(test)]
mod tests {
    use super::{graphql_string, typescript_object_key};

    #[test]
    fn graphql_strings_escape_quotes_backslashes_and_line_breaks() {
        assert_eq!(graphql_string("say \"hi\"\\\n\tyou"), r#""say \"hi\"\\\n\tyou""#);
    }

    #[test]
    fn object_keys_are_quoted_only_when_needed() {
        for (name, expected) in [
            ("userId", "userId"),
            ("class", "class"),
            ("x-id", r#"["x-id"]"#),
            ("a\"]: 1", r#"["a\"]: 1"]"#),
            ("__proto__", r#"["__proto__"]"#),
        ] {
            assert_eq!(typescript_object_key(name), expected);
        }
    }
}
