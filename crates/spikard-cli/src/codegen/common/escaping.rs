//! Language-specific string escaping utilities for code generation.
//!
//! This module provides unified escaping functions for strings that will be embedded
//! in generated code across multiple languages. Each language has specific quote characters,
//! escape sequences, and special cases that must be handled correctly to produce valid,
//! compilable code.
//!
//! # Examples
//!
//! ```no_run
//! use spikard_cli::codegen::common::escaping::{EscapeContext, escape_quotes, escape_for_docstring};
//!
//! // Escape quotes for a Python single-quoted string
//! let python_str = escape_quotes("it's a string", EscapeContext::Python);
//! assert!(python_str.contains("\\'"));
//!
//! // Escape for a Python docstring (triple-quoted)
//! let docstring = escape_for_docstring("The description says \"\"\"", EscapeContext::Python);
//! assert!(!docstring.contains("\"\"\""));
//! ```

/// Language context for determining escape sequences and quote characters.
///
/// Different languages have different conventions for string literals:
/// - **Python**: Uses both single/double quotes and triple-quotes for docstrings
/// - **JavaScript/TypeScript**: Supports template literals with backticks, and single/double quotes
/// - **Ruby**: Uses both single and double quotes with different escape rules
/// - **PHP**: Requires strict escaping of backslashes and quotes
/// - **Rust**: Raw strings and standard escape sequences
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeContext {
    /// Python (3.11+): Handles single/double quotes and triple-quoted strings
    Python,
    /// JavaScript/TypeScript: Template literals with backtick support
    JavaScript,
    /// Ruby: Single and double quoted strings with different escape sequences
    Ruby,
    /// PHP: Single and double quoted strings with strict escaping rules
    Php,
    /// Rust: Standard escape sequences and raw strings
    Rust,
}

/// Escape a string for use in a single-quoted string literal in the target language.
///
/// This handles language-specific quote character escaping and necessary backslash escaping.
/// The result can be safely embedded in a single-quoted string of the target language.
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context
///
/// # Returns
///
/// A string with appropriate escape sequences for the target language's single-quoted strings
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_quotes};
///
/// // Escape for PHP single-quoted strings
/// assert_eq!(escape_quotes("path\\to\\file", EscapeContext::Php), "path\\\\to\\\\file");
/// assert_eq!(escape_quotes("it's", EscapeContext::Php), "it\\'s");
///
/// // Escape for Ruby single-quoted strings
/// assert_eq!(escape_quotes("it's", EscapeContext::Ruby), "it\\'s");
/// ```
#[must_use]
pub fn escape_quotes(s: &str, context: EscapeContext) -> String {
    match context {
        EscapeContext::Python => s.replace('\\', "\\\\").replace('\'', "\\'"),
        EscapeContext::JavaScript => s.replace('\\', "\\\\").replace('\'', "\\'"),
        EscapeContext::Ruby => s.replace('\\', "\\\\").replace('\'', "\\'"),
        EscapeContext::Php => s.replace('\\', "\\\\").replace('\'', "\\'"),
        EscapeContext::Rust => s.replace('\\', "\\\\").replace('\'', "\\'"),
    }
}

/// Escape a string for use in double-quoted string literals.
///
/// This handles double-quote escaping, backslash escaping, and any language-specific
/// special characters (like dollar signs in template strings).
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context
///
/// # Returns
///
/// A string with appropriate escape sequences for the target language's double-quoted strings
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_double_quotes};
///
/// // Python and Ruby double-quoted strings need standard escaping
/// assert_eq!(escape_double_quotes("say \"hi\"", EscapeContext::Python), "say \\\"hi\\\"");
/// ```
#[must_use]
pub fn escape_double_quotes(s: &str, context: EscapeContext) -> String {
    match context {
        EscapeContext::Python | EscapeContext::Rust => s.replace('\\', "\\\\").replace('"', "\\\""),
        EscapeContext::JavaScript => s.replace('\\', "\\\\").replace('"', "\\\""),
        EscapeContext::Ruby => s.replace('\\', "\\\\").replace('"', "\\\""),
        EscapeContext::Php => s.replace('\\', "\\\\").replace('"', "\\\""),
    }
}

/// Escape a string for use in template literals or backtick-delimited strings.
///
/// Template literals are used in JavaScript/TypeScript and some other languages.
/// They require escaping of backticks and dollar signs (for interpolation).
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context
///
/// # Returns
///
/// A string with appropriate escape sequences for template literal context
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_template_literal};
///
/// // JavaScript template literals need backtick and dollar-sign escaping
/// assert_eq!(escape_template_literal("hello $name", EscapeContext::JavaScript), "hello \\$name");
/// assert_eq!(escape_template_literal("say `hi`", EscapeContext::JavaScript), "say \\`hi\\`");
/// ```
#[must_use]
pub fn escape_template_literal(s: &str, context: EscapeContext) -> String {
    match context {
        EscapeContext::JavaScript => s.replace('\\', "\\\\").replace('`', "\\`").replace('$', "\\$"),
        EscapeContext::Python | EscapeContext::Ruby | EscapeContext::Php | EscapeContext::Rust => {
            s.replace('\\', "\\\\").replace('"', "\\\"")
        }
    }
}

/// Escape a string for use in docstrings or documentation comments.
///
/// Docstrings have language-specific delimiters and rules:
/// - **Python**: Triple-quoted strings (`"""`) with different escape patterns
/// - **JavaScript/TypeScript**: `JSDoc` comments with `/**` and `*/`
/// - **Ruby**: YARD documentation with special comment markers
/// - **PHP**: `PHPDoc` comments with special markers
/// - **Rust**: rustdoc with `///` or `//!`
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context
///
/// # Returns
///
/// A string escaped for safe embedding in docstrings of the target language
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_for_docstring};
///
/// // Python docstrings use triple quotes, which must be escaped
/// let result = escape_for_docstring("Description with \"\"\" in it", EscapeContext::Python);
/// assert!(!result.contains("\"\"\""));
/// assert!(result.contains("\\\""));
/// ```
#[must_use]
pub fn escape_for_docstring(s: &str, context: EscapeContext) -> String {
    match context {
        EscapeContext::Python => {
            let text = s.replace('\\', "\\\\").replace("\"\"\"", "\" \" \"");
            // A quote at the end would run into the closing ones.
            text.strip_suffix('"')
                .map_or_else(|| text.clone(), |start| format!("{start}\\\""))
        }
        EscapeContext::JavaScript => s.replace("*/", "*\\/").replace('\\', "\\\\").replace('"', "\\\""),
        EscapeContext::Ruby => s.replace('\\', "\\\\").replace('"', "\\\""),
        EscapeContext::Php => s.replace("*/", "*\\/").replace('\\', "\\\\").replace('"', "\\\""),
        EscapeContext::Rust => s.replace('\\', "\\\\").replace('"', "\\\""),
    }
}

/// Put `text` on one line of a comment, without a sequence that ends the comment.
///
/// The words stay readable, but not every byte survives: line breaks become spaces, and `*/` and the
/// PHP closing tag `?>` are taken apart. Use it only for prose, never for a value the code compares.
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::comment_text;
///
/// assert_eq!(comment_text("Any /files/*/meta\nsecond line"), "Any /files/* /meta second line");
/// ```
#[must_use]
pub fn comment_text(text: &str) -> String {
    text.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace("*/", "* /")
        .replace("?>", "? >")
}

/// Escape a string for use in GraphQL SDL (Schema Definition Language) descriptions.
///
/// GraphQL SDL uses triple-quoted strings for descriptions, similar to Python.
/// However, the escape rules are different - we need to escape triple quotes
/// with backslashes.
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context (mostly for consistency in codegen)
///
/// # Returns
///
/// A string escaped for safe embedding in GraphQL SDL descriptions
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_graphql_sdl_description};
///
/// // GraphQL SDL descriptions use triple quotes
/// let result = escape_graphql_sdl_description("Has \"\"\" in description", EscapeContext::Python);
/// assert!(result.contains("\\\\\\\""));
/// ```
#[must_use]
pub fn escape_graphql_sdl_description(s: &str, _context: EscapeContext) -> String {
    s.replace("\"\"\"", "\\\"\\\"\\\"")
}

/// Escape a string for use in GraphQL SDL (Schema Definition Language) as a complete quoted string.
///
/// This handles escaping for string values within GraphQL SDL (like argument defaults,
/// directive values, etc.), which use standard GraphQL string escaping rules.
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context
///
/// # Returns
///
/// A string escaped for safe embedding in GraphQL SDL quoted strings
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_graphql_string};
///
/// // Standard GraphQL string escaping
/// assert_eq!(escape_graphql_string("hello \"world\"", EscapeContext::Rust), "hello \\\"world\\\"");
/// ```
#[must_use]
pub fn escape_graphql_string(s: &str, _context: EscapeContext) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Escape a string for embedding in JSON strings.
///
/// JSON has strict escaping rules for special characters including quotes,
/// backslashes, newlines, tabs, and control characters.
///
/// # Arguments
///
/// * `s` - The string to escape
/// * `context` - The target language context
///
/// # Returns
///
/// A string with JSON-safe escape sequences
///
/// # Examples
///
/// ```no_run
/// use spikard_cli::codegen::common::escaping::{EscapeContext, escape_json_string};
///
/// let result = escape_json_string("line1\nline2\t\"quoted\"", EscapeContext::Rust);
/// assert!(result.contains("\\n"));
/// assert!(result.contains("\\t"));
/// assert!(result.contains("\\\""));
/// ```
#[must_use]
pub fn escape_json_string(s: &str, _context: EscapeContext) -> String {
    let mut result = String::new();
    for ch in s.chars() {
        match ch {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            '\x08' => result.push_str("\\b"),
            '\x0C' => result.push_str("\\f"),
            c if c.is_control() => {
                result.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => result.push(c),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    mod python {
        use super::*;

        #[test]
        fn test_escape_quotes_simple() {
            assert_eq!(escape_quotes("hello", EscapeContext::Python), "hello");
        }

        #[test]
        fn test_escape_quotes_single_quote() {
            assert_eq!(escape_quotes("it's a string", EscapeContext::Python), "it\\'s a string");
        }

        #[test]
        fn test_escape_quotes_backslash() {
            assert_eq!(
                escape_quotes("path\\to\\file", EscapeContext::Python),
                "path\\\\to\\\\file"
            );
        }

        #[test]
        fn test_escape_double_quotes() {
            assert_eq!(
                escape_double_quotes("say \"hello\"", EscapeContext::Python),
                "say \\\"hello\\\""
            );
        }

        #[test]
        fn test_escape_for_docstring_triple_quotes() {
            let result = escape_for_docstring("Description with \"\"\" in it", EscapeContext::Python);
            assert!(!result.contains("\"\"\""));
            assert_eq!(result, "Description with \" \" \" in it");
        }

        #[test]
        fn a_docstring_keeps_backslashes_and_is_not_closed_by_its_last_quote() {
            assert_eq!(
                escape_for_docstring("In C:\\users, say \"hi\"", EscapeContext::Python),
                "In C:\\\\users, say \"hi\\\""
            );
        }

        #[test]
        fn comment_text_stays_on_one_line_and_inside_its_comment() {
            assert_eq!(
                comment_text("one\r\n  two */ three\u{2028}?> four"),
                "one two * / three ? > four"
            );
        }

        #[test]
        fn test_escape_graphql_sdl_description() {
            let result = escape_graphql_sdl_description("Has \"\"\" in description", EscapeContext::Python);
            assert!(result.contains("\\\"\\\"\\\""));
            assert_eq!(result, "Has \\\"\\\"\\\" in description");
        }

        #[test]
        fn test_escape_docstring_multiple_triple_quotes() {
            let result = escape_for_docstring("First \"\"\" and second \"\"\"", EscapeContext::Python);
            assert!(!result.contains("\"\"\""));
        }
    }

    mod php {
        use super::*;

        #[test]
        fn test_escape_quotes_simple() {
            assert_eq!(escape_quotes("hello", EscapeContext::Php), "hello");
        }

        #[test]
        fn test_escape_quotes_single_quote() {
            assert_eq!(escape_quotes("it's a string", EscapeContext::Php), "it\\'s a string");
        }

        #[test]
        fn test_escape_quotes_backslash() {
            assert_eq!(
                escape_quotes("path\\to\\file", EscapeContext::Php),
                "path\\\\to\\\\file"
            );
        }

        #[test]
        fn test_escape_double_quotes() {
            assert_eq!(
                escape_double_quotes("say \"hello\"", EscapeContext::Php),
                "say \\\"hello\\\""
            );
        }

        #[test]
        fn test_escape_quotes_combined() {
            assert_eq!(escape_quotes("path\\it's", EscapeContext::Php), "path\\\\it\\'s");
        }
    }

    mod javascript {
        use super::*;

        #[test]
        fn test_escape_quotes_simple() {
            assert_eq!(escape_quotes("hello", EscapeContext::JavaScript), "hello");
        }

        #[test]
        fn test_escape_quotes_single_quote() {
            assert_eq!(
                escape_quotes("it's a string", EscapeContext::JavaScript),
                "it\\'s a string"
            );
        }

        #[test]
        fn test_escape_template_literal_backtick() {
            assert_eq!(
                escape_template_literal("say `hi`", EscapeContext::JavaScript),
                "say \\`hi\\`"
            );
        }

        #[test]
        fn test_escape_template_literal_dollar_sign() {
            assert_eq!(
                escape_template_literal("hello $name", EscapeContext::JavaScript),
                "hello \\$name"
            );
        }

        #[test]
        fn test_escape_template_literal_combined() {
            assert_eq!(
                escape_template_literal("say `$name`", EscapeContext::JavaScript),
                "say \\`\\$name\\`"
            );
        }

        #[test]
        fn test_escape_for_docstring_jsdoc() {
            let result = escape_for_docstring("Some text */", EscapeContext::JavaScript);
            assert!(!result.contains("*/"));
        }
    }

    mod ruby {
        use super::*;

        #[test]
        fn test_escape_quotes_simple() {
            assert_eq!(escape_quotes("hello", EscapeContext::Ruby), "hello");
        }

        #[test]
        fn test_escape_quotes_single_quote() {
            assert_eq!(escape_quotes("it's a string", EscapeContext::Ruby), "it\\'s a string");
        }

        #[test]
        fn test_escape_quotes_backslash() {
            assert_eq!(
                escape_quotes("path\\to\\file", EscapeContext::Ruby),
                "path\\\\to\\\\file"
            );
        }

        #[test]
        fn test_escape_double_quotes() {
            assert_eq!(
                escape_double_quotes("say \"hello\"", EscapeContext::Ruby),
                "say \\\"hello\\\""
            );
        }
    }

    mod json {
        use super::*;

        #[test]
        fn test_escape_json_simple() {
            assert_eq!(escape_json_string("hello", EscapeContext::Rust), "hello");
        }

        #[test]
        fn test_escape_json_double_quote() {
            assert_eq!(
                escape_json_string("say \"hello\"", EscapeContext::Rust),
                "say \\\"hello\\\""
            );
        }

        #[test]
        fn test_escape_json_newline() {
            assert_eq!(escape_json_string("line1\nline2", EscapeContext::Rust), "line1\\nline2");
        }

        #[test]
        fn test_escape_json_tab() {
            assert_eq!(escape_json_string("col1\tcol2", EscapeContext::Rust), "col1\\tcol2");
        }

        #[test]
        fn test_escape_json_combined() {
            let result = escape_json_string("path\\to\\file with \"quotes\"\nand\ttabs", EscapeContext::Rust);
            assert!(result.contains("\\\\"));
            assert!(result.contains("\\\""));
            assert!(result.contains("\\n"));
            assert!(result.contains("\\t"));
        }
    }

    mod graphql {
        use super::*;

        #[test]
        fn test_escape_graphql_string() {
            assert_eq!(
                escape_graphql_string("hello \"world\"", EscapeContext::Rust),
                "hello \\\"world\\\""
            );
        }

        #[test]
        fn test_escape_graphql_backslash() {
            assert_eq!(
                escape_graphql_string("path\\to\\file", EscapeContext::Rust),
                "path\\\\to\\\\file"
            );
        }
    }

    mod consistency {
        use super::*;

        #[test]
        fn test_all_contexts_handle_empty_string() {
            for context in &[
                EscapeContext::Python,
                EscapeContext::JavaScript,
                EscapeContext::Ruby,
                EscapeContext::Php,
                EscapeContext::Rust,
            ] {
                assert_eq!(escape_quotes("", *context), "");
                assert_eq!(escape_double_quotes("", *context), "");
            }
        }

        #[test]
        fn test_all_contexts_escape_backslash() {
            for context in &[
                EscapeContext::Python,
                EscapeContext::JavaScript,
                EscapeContext::Ruby,
                EscapeContext::Php,
                EscapeContext::Rust,
            ] {
                assert!(escape_quotes("\\", *context).contains("\\\\"));
            }
        }

        #[test]
        fn test_docstring_all_contexts() {
            for context in &[
                EscapeContext::Python,
                EscapeContext::JavaScript,
                EscapeContext::Ruby,
                EscapeContext::Php,
                EscapeContext::Rust,
            ] {
                let result = escape_for_docstring("test string", *context);
                assert!(!result.is_empty());
            }
        }
    }
}
