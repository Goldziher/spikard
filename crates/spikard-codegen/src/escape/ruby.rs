//! Ruby 3.2 and later.

use super::names::{Case, Naming, with_underscore};
use super::{Escaped, IdentifierKind, text};

pub(super) const NAMING: Naming = Naming {
    case,
    is_reserved,
    rename: with_underscore,
};

/// Keywords, and methods that a generated one must not replace.
const KEYWORDS: &[&str] = &[
    "BEGIN",
    "END",
    "alias",
    "and",
    "begin",
    "break",
    "case",
    "class",
    "def",
    "do",
    "else",
    "elsif",
    "end",
    "ensure",
    "false",
    "for",
    "freeze",
    "hash",
    "if",
    "in",
    "initialize",
    "method",
    "module",
    "next",
    "nil",
    "not",
    "object_id",
    "or",
    "public_send",
    "raise",
    "redo",
    "rescue",
    "retry",
    "return",
    "self",
    "send",
    "super",
    "then",
    "true",
    "undef",
    "unless",
    "until",
    "when",
    "while",
    "yield",
];

/// Classes that a generated one would reopen or hide.
const TYPES: &[&str] = &[
    "Array",
    "BasicObject",
    "Class",
    "Comparable",
    "Complex",
    "Data",
    "Date",
    "DateTime",
    "Dir",
    "Encoding",
    "Enumerable",
    "Enumerator",
    "Exception",
    "FalseClass",
    "Fiber",
    "File",
    "Float",
    "Hash",
    "Integer",
    "Kernel",
    "Marshal",
    "Method",
    "Module",
    "Monitor",
    "Mutex",
    "NilClass",
    "Numeric",
    "Object",
    "Proc",
    "Process",
    "Queue",
    "Random",
    "Range",
    "Rational",
    "Regexp",
    "Set",
    "Signal",
    "StandardError",
    "String",
    "Struct",
    "Symbol",
    "Thread",
    "Time",
    "TrueClass",
];

/// Comments of the form `name: value` that change how Ruby reads the file.
const MAGIC_COMMENTS: &[&str] = &[
    "frozen_string_literal",
    "shareable_constant_value",
    "warn_indent",
    "warn_past_scope",
];

const fn case(kind: IdentifierKind) -> Case {
    match kind {
        IdentifierKind::Type => Case::Pascal,
        IdentifierKind::Function | IdentifierKind::Variable => Case::Snake,
        IdentifierKind::Constant | IdentifierKind::Variant => Case::Screaming,
    }
}

fn is_reserved(name: &str, kind: IdentifierKind) -> bool {
    KEYWORDS.contains(&name) || (kind == IdentifierKind::Type && TYPES.contains(&name))
}

/// `text` as an identifier. A reserved word gets an underscore: `end` is `end_`.
#[must_use]
pub fn identifier(text: &str, kind: IdentifierKind) -> Escaped {
    NAMING.identifier(text, kind, None)
}

/// `text` as a string literal in double quotes, without interpolation.
#[must_use]
pub fn string_literal(text: &str) -> Escaped {
    text::double_quoted(text, &['#'], text::braced_code_point)
}

/// `text` as `#` comments without magic comments and YARD tags.
#[must_use]
pub fn comment(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "#", defuse)
}

/// The same as [`comment`]: documentation is written in ordinary comments.
#[must_use]
pub fn docstring(text: &str, indent: usize) -> Escaped {
    comment(text, indent)
}

fn defuse(line: &str) -> String {
    let is_magic = line.split_once(':').is_some_and(|(key, _)| {
        let key = key.trim().to_ascii_lowercase().replace('-', "_");
        MAGIC_COMMENTS.contains(&key.as_str())
    });
    let line = text::break_encoding_declaration(&text::escape_tags(line)).replace("-*", "-\\*");
    if is_magic { format!("\\{line}") } else { line }
}

#[cfg(test)]
mod tests {
    use super::{comment, docstring, identifier, string_literal};
    use crate::escape::IdentifierKind;

    #[test]
    fn identifiers_follow_the_naming_convention() {
        for (kind, expected) in [
            (IdentifierKind::Type, "UserId"),
            (IdentifierKind::Function, "user_id"),
            (IdentifierKind::Variable, "user_id"),
            (IdentifierKind::Constant, "USER_ID"),
            (IdentifierKind::Variant, "USER_ID"),
        ] {
            assert_eq!(identifier("user-id", kind).as_str(), expected);
        }
    }

    #[test]
    fn reserved_words_get_an_underscore() {
        for (text, kind, expected) in [
            ("end", IdentifierKind::Variable, "end_"),
            ("end", IdentifierKind::Constant, "END_"),
            ("initialize", IdentifierKind::Function, "initialize_"),
            ("object", IdentifierKind::Type, "Object_"),
            ("object", IdentifierKind::Variable, "object"),
        ] {
            assert_eq!(identifier(text, kind).as_str(), expected);
        }
    }

    #[test]
    fn string_literals_do_not_interpolate() {
        assert_eq!(
            string_literal("\"a\\\n#{b} #@c\0\u{202e}é").as_str(),
            r##""\"a\\\n\#{b} \#@c\u{0}\u{202e}é""##
        );
    }

    #[test]
    fn comments_contain_no_magic_comments_or_tags() {
        assert_eq!(
            comment("Frozen-String-Literal: true\n-*- coding: x -*-\n@!parse x", 2).as_str(),
            "# \\Frozen-String-Literal: true\n  # -\\*- coding\\: x -\\*-\n  # \\@!parse x"
        );
        assert_eq!(comment("Note: true", 0).as_str(), "# Note: true");
    }

    #[test]
    fn docstrings_are_comments() {
        assert_eq!(docstring("one\n\ntwo", 2), comment("one\n\ntwo", 2));
    }
}
