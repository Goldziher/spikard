//! TypeScript and JavaScript modules (ES2015 and later).

use super::names::{Case, Naming, with_underscore};
use super::{Escaped, IdentifierKind, text};

pub(super) const NAMING: Naming = Naming {
    case,
    is_reserved,
    rename: with_underscore,
};

/// Words that are reserved in a module, and `constructor`, which a class gives a meaning.
const KEYWORDS: &[&str] = &[
    "arguments",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "constructor",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "eval",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

/// Global types that generated code uses.
const TYPES: &[&str] = &[
    "Array",
    "ArrayBuffer",
    "Boolean",
    "Date",
    "Error",
    "Function",
    "Map",
    "Number",
    "Object",
    "Omit",
    "Partial",
    "Promise",
    "Readonly",
    "Record",
    "RegExp",
    "Request",
    "Response",
    "Set",
    "String",
    "Symbol",
    "Uint8Array",
];

/// Names of numbers, which a member of an `enum` cannot have.
const NUMBERS: &[&str] = &["Infinity", "NaN"];

const fn case(kind: IdentifierKind) -> Case {
    match kind {
        IdentifierKind::Type | IdentifierKind::Variant => Case::Pascal,
        IdentifierKind::Function | IdentifierKind::Variable => Case::Camel,
        IdentifierKind::Constant => Case::Screaming,
    }
}

fn is_reserved(name: &str, kind: IdentifierKind) -> bool {
    KEYWORDS.contains(&name)
        || (kind == IdentifierKind::Type && TYPES.contains(&name))
        || (kind == IdentifierKind::Variant && NUMBERS.contains(&name))
}

/// `text` as an identifier. A reserved word gets an underscore: `class` is `class_`.
#[must_use]
pub fn identifier(text: &str, kind: IdentifierKind) -> Escaped {
    NAMING.identifier(text, kind, None)
}

/// `text` as a string literal in double quotes. It is not a template literal.
#[must_use]
pub fn string_literal(text: &str) -> Escaped {
    text::double_quoted(text, &[], text::braced_code_point)
}

/// `text` as `//` comments without compiler directives such as `@ts-nocheck`.
#[must_use]
pub fn comment(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "//", text::escape_tags)
}

/// `text` as a `/** */` comment without tags.
#[must_use]
pub fn docstring(text: &str, indent: usize) -> Escaped {
    text::block_comment(text, indent)
}

#[cfg(test)]
mod tests {
    use super::{comment, docstring, identifier, string_literal};
    use crate::escape::IdentifierKind;

    #[test]
    fn identifiers_follow_the_naming_convention() {
        for (kind, expected) in [
            (IdentifierKind::Type, "UserId"),
            (IdentifierKind::Function, "userId"),
            (IdentifierKind::Variable, "userId"),
            (IdentifierKind::Constant, "USER_ID"),
            (IdentifierKind::Variant, "UserId"),
        ] {
            assert_eq!(identifier("user-id", kind).as_str(), expected);
        }
    }

    #[test]
    fn reserved_words_get_an_underscore() {
        for (text, kind, expected) in [
            ("class", IdentifierKind::Variable, "class_"),
            ("constructor", IdentifierKind::Function, "constructor_"),
            ("object", IdentifierKind::Type, "Object_"),
            ("object", IdentifierKind::Variable, "object"),
            ("class", IdentifierKind::Type, "Class"),
            ("infinity", IdentifierKind::Variant, "Infinity_"),
            ("NaN", IdentifierKind::Variable, "naN"),
        ] {
            assert_eq!(identifier(text, kind).as_str(), expected);
        }
    }

    #[test]
    fn string_literals_escape_quotes_backslashes_and_invisible_characters() {
        assert_eq!(
            string_literal("\"a\\\n'${b}`\0\u{2028}é").as_str(),
            r#""\"a\\\n'${b}`\u{0}\u{2028}é""#
        );
    }

    #[test]
    fn a_comment_contains_no_directive() {
        assert_eq!(
            comment("@ts-nocheck\u{2028}injected()", 2).as_str(),
            "// \\@ts-nocheck\n  // injected()"
        );
    }

    #[test]
    fn a_docstring_cannot_be_closed_by_its_text() {
        assert_eq!(docstring("a */ @b", 0).as_str(), "/** a *\\/ \\@b */");
    }
}
