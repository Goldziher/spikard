//! Rust 2024.

use super::names::{Case, Naming};
use super::{Escaped, IdentifierKind, text};

pub(super) const NAMING: Naming = Naming {
    case,
    is_reserved,
    rename,
};

/// Strict and reserved keywords.
const KEYWORDS: &[&str] = &[
    "Self", "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "macro",
    "match", "mod", "move", "mut", "override", "priv", "pub", "ref", "return", "self", "static", "struct", "super",
    "trait", "true", "try", "type", "typeof", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Keywords that cannot be written as `r#name`.
const NEVER_RAW: &[&str] = &["Self", "crate", "self", "super"];

/// Prelude names that generated code uses unqualified.
const TYPES: &[&str] = &[
    "Box",
    "Clone",
    "Copy",
    "Default",
    "Drop",
    "Eq",
    "Err",
    "Fn",
    "From",
    "Into",
    "Iterator",
    "None",
    "Ok",
    "Option",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "Result",
    "Send",
    "Some",
    "String",
    "Sync",
    "ToString",
    "TryFrom",
    "TryInto",
    "Vec",
];

const fn case(kind: IdentifierKind) -> Case {
    match kind {
        IdentifierKind::Type | IdentifierKind::Variant => Case::Pascal,
        IdentifierKind::Function | IdentifierKind::Variable => Case::Snake,
        IdentifierKind::Constant => Case::Screaming,
    }
}

fn is_reserved(name: &str, kind: IdentifierKind) -> bool {
    KEYWORDS.contains(&name) || (kind == IdentifierKind::Type && TYPES.contains(&name))
}

fn rename(name: &str) -> String {
    if TYPES.contains(&name) || NEVER_RAW.contains(&name) {
        super::names::with_underscore(name)
    } else {
        format!("r#{name}")
    }
}

/// `text` as an identifier. A keyword becomes a raw identifier: `type` is `r#type`.
#[must_use]
pub fn identifier(text: &str, kind: IdentifierKind) -> Escaped {
    NAMING.identifier(text, kind, None)
}

/// `text` as a string literal. It must not be the first argument of `format!`, which would read the
/// braces in it.
#[must_use]
pub fn string_literal(text: &str) -> Escaped {
    text::double_quoted(text, &[], text::braced_code_point)
}

/// `text` as `//` comments.
#[must_use]
pub fn comment(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "//", str::to_owned)
}

/// `text` as `///` comments that contain no code block, because `cargo test` compiles and runs
/// those. Fences lose their meaning and white space is collapsed.
#[must_use]
pub fn docstring(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "///", without_code_blocks)
}

fn without_code_blocks(line: &str) -> String {
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    line.replace("```", "\\`\\`\\`").replace("~~~", "\\~\\~\\~")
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
            (IdentifierKind::Variant, "UserId"),
        ] {
            assert_eq!(identifier("user-id", kind).as_str(), expected);
        }
    }

    #[test]
    fn reserved_words_are_raw_or_get_an_underscore() {
        for (text, kind, expected) in [
            ("type", IdentifierKind::Variable, "r#type"),
            ("gen", IdentifierKind::Function, "r#gen"),
            ("self", IdentifierKind::Variable, "self_"),
            ("crate", IdentifierKind::Variable, "crate_"),
            ("self", IdentifierKind::Variant, "Self_"),
            ("option", IdentifierKind::Type, "Option_"),
            ("option", IdentifierKind::Variant, "Option"),
            ("type", IdentifierKind::Type, "Type"),
        ] {
            assert_eq!(identifier(text, kind).as_str(), expected);
        }
    }

    #[test]
    fn string_literals_escape_quotes_backslashes_and_invisible_characters() {
        assert_eq!(
            string_literal("\"a\\\n{b}\0\u{202e}é").as_str(),
            r#""\"a\\\n{b}\u{0}\u{202e}é""#
        );
    }

    #[test]
    fn every_line_of_a_comment_is_marked() {
        assert_eq!(
            comment("one\n\ntwo\rthree", 4).as_str(),
            "// one\n    //\n    // two\n    // three"
        );
    }

    #[test]
    fn docstrings_contain_no_code_blocks() {
        assert_eq!(
            docstring("Text\n    indented\n-     item\n````rust\n~~~", 0).as_str(),
            "/// Text\n/// indented\n/// - item\n/// \\`\\`\\``rust\n/// \\~\\~\\~"
        );
    }
}
