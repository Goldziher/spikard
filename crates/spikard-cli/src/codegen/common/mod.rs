//! Common utilities for code generation across all language targets.
//!
//! Case conversion and escaping for the generators that do not use the back ends of `spikard-codegen`.

pub mod case_conversion;
pub mod escaping;
mod literals;

pub use case_conversion::{to_camel_case, to_kebab_case, to_pascal_case, to_snake_case};
pub use escaping::{
    EscapeContext, escape_double_quotes, escape_for_docstring, escape_graphql_sdl_description, escape_graphql_string,
    escape_json_string, escape_quotes, escape_template_literal,
};

pub(crate) use literals::{python_bool, typescript_object_key};

/// End `code` with a newline if it does not already.
pub(crate) fn ensure_trailing_newline(mut code: String) -> String {
    if !code.ends_with('\n') {
        code.push('\n');
    }
    code
}
