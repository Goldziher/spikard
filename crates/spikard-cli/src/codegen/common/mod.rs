//! Common utilities for code generation across all language targets.
//!
//! Identifiers, literals and comments come from [`spikard_codegen::escape`].

mod literals;

pub(crate) use literals::{graphql_string, python_bool, typescript_object_key};

/// End `code` with a newline if it does not already.
pub(crate) fn ensure_trailing_newline(mut code: String) -> String {
    if !code.ends_with('\n') {
        code.push('\n');
    }
    code
}
