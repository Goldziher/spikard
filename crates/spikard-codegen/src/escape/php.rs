//! PHP 8.2 and later.

use super::names::{Case, Naming, with_underscore};
use super::{Escaped, IdentifierKind, text};

pub(super) const NAMING: Naming = Naming {
    case,
    is_reserved,
    rename: with_underscore,
};

/// Keywords, in lower case because PHP ignores their case.
const KEYWORDS: &[&str] = &[
    "abstract",
    "and",
    "array",
    "as",
    "break",
    "callable",
    "case",
    "catch",
    "class",
    "clone",
    "const",
    "continue",
    "declare",
    "default",
    "die",
    "do",
    "echo",
    "else",
    "elseif",
    "empty",
    "enddeclare",
    "endfor",
    "endforeach",
    "endif",
    "endswitch",
    "endwhile",
    "enum",
    "eval",
    "exit",
    "extends",
    "final",
    "finally",
    "fn",
    "for",
    "foreach",
    "function",
    "global",
    "goto",
    "if",
    "implements",
    "include",
    "include_once",
    "instanceof",
    "insteadof",
    "interface",
    "isset",
    "list",
    "match",
    "namespace",
    "new",
    "or",
    "print",
    "private",
    "protected",
    "public",
    "readonly",
    "require",
    "require_once",
    "return",
    "static",
    "switch",
    "throw",
    "trait",
    "try",
    "unset",
    "use",
    "var",
    "while",
    "xor",
    "yield",
];

/// Built-in types, which cannot name a class, and classes that generated code uses unqualified. In
/// lower case.
const TYPES: &[&str] = &[
    "attribute",
    "backedenum",
    "bool",
    "closure",
    "datetimeimmutable",
    "datetimeinterface",
    "error",
    "exception",
    "false",
    "float",
    "int",
    "iterable",
    "jsonserializable",
    "mixed",
    "never",
    "null",
    "numeric",
    "object",
    "parent",
    "resource",
    "self",
    "stdclass",
    "string",
    "stringable",
    "throwable",
    "true",
    "unitenum",
    "void",
];

const fn case(kind: IdentifierKind) -> Case {
    match kind {
        IdentifierKind::Type | IdentifierKind::Variant => Case::Pascal,
        IdentifierKind::Function | IdentifierKind::Variable => Case::Camel,
        IdentifierKind::Constant => Case::Screaming,
    }
}

/// The `$` keeps variables apart from keywords, so only `$this` is reserved among them.
fn is_reserved(name: &str, kind: IdentifierKind) -> bool {
    if kind == IdentifierKind::Variable {
        return name == "this";
    }
    let name = name.to_ascii_lowercase();
    KEYWORDS.contains(&name.as_str())
        || (matches!(kind, IdentifierKind::Type | IdentifierKind::Constant) && TYPES.contains(&name.as_str()))
}

/// `text` as an identifier, without a `$`. A reserved word gets an underscore: `list` is `List_`.
#[must_use]
pub fn identifier(text: &str, kind: IdentifierKind) -> Escaped {
    NAMING.identifier(text, kind, None)
}

/// `text` as a string literal in double quotes, without interpolation.
#[must_use]
pub fn string_literal(text: &str) -> Escaped {
    text::double_quoted(text, &['$'], text::braced_code_point)
}

/// `text` as `//` comments. `?>` would end the PHP code even there, so it is split.
#[must_use]
pub fn comment(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "//", |line| text::escape_tags(line).replace("?>", "?\\>"))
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
    fn reserved_words_get_an_underscore_in_any_case() {
        for (text, kind, expected) in [
            ("list", IdentifierKind::Type, "List_"),
            ("string", IdentifierKind::Type, "String_"),
            ("string", IdentifierKind::Variant, "String"),
            ("class", IdentifierKind::Variant, "Class_"),
            ("class", IdentifierKind::Constant, "CLASS_"),
            ("null", IdentifierKind::Constant, "NULL_"),
            ("include once", IdentifierKind::Constant, "INCLUDE_ONCE_"),
            ("requireOnce", IdentifierKind::Function, "requireOnce"),
            ("list", IdentifierKind::Function, "list_"),
            ("list", IdentifierKind::Variable, "list"),
            ("this", IdentifierKind::Variable, "this_"),
        ] {
            assert_eq!(identifier(text, kind).as_str(), expected);
        }
    }

    #[test]
    fn string_literals_do_not_interpolate() {
        assert_eq!(
            string_literal("\"a\\\n$b {$c}\0\u{202e}é").as_str(),
            r#""\"a\\\n\$b {\$c}\u{0}\u{202e}é""#
        );
    }

    #[test]
    fn a_comment_does_not_end_the_code() {
        assert_eq!(comment("a ?> b\n@var c", 2).as_str(), "// a ?\\> b\n  // \\@var c");
    }

    #[test]
    fn a_docstring_cannot_be_closed_by_its_text() {
        assert_eq!(docstring("a */ ?> b", 0).as_str(), "/** a *\\/ ?> b */");
    }
}
