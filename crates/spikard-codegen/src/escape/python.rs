//! Python 3.10 and later.

use super::names::{Case, Naming, with_underscore};
use super::{Escaped, IdentifierKind, text};

pub(super) const NAMING: Naming = Naming {
    case,
    is_reserved,
    rename: with_underscore,
};

/// Keywords, and the names of the first parameter of a method.
const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "cls", "continue", "def",
    "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "nonlocal", "not", "or", "pass", "raise", "return", "self", "try", "while", "with", "yield",
];

/// Classes that generated code uses unqualified.
const TYPES: &[&str] = &[
    "Annotated",
    "Any",
    "BaseException",
    "BaseModel",
    "Callable",
    "Enum",
    "Exception",
    "Field",
    "Generic",
    "Literal",
    "Mapping",
    "Optional",
    "Protocol",
    "Sequence",
    "Struct",
    "TypeError",
    "TypedDict",
    "Union",
    "ValueError",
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

/// `text` as an identifier. A keyword gets an underscore: `class` is `class_`. Soft keywords, such
/// as `type` and `match`, are valid names and stay as they are.
#[must_use]
pub fn identifier(text: &str, kind: IdentifierKind) -> Escaped {
    NAMING.identifier(text, kind, None)
}

/// `text` as a string literal. It is not an f-string.
#[must_use]
pub fn string_literal(text: &str) -> Escaped {
    text::double_quoted(text, &[], |character| match u32::from(character) {
        code @ 0..=0xff => format!("\\x{code:02x}"),
        code @ 0x100..=0xffff => format!("\\u{code:04x}"),
        code => format!("\\U{code:08x}"),
    })
}

/// `text` as `#` comments, none of which declares the encoding of the file.
#[must_use]
pub fn comment(text: &str, indent: usize) -> Escaped {
    text::line_comment(text, indent, "#", text::break_encoding_declaration)
}

/// `text` as a docstring in triple quotes that contains no doctest.
#[must_use]
pub fn docstring(text: &str, indent: usize) -> Escaped {
    let lines: Vec<String> = text::lines(text)
        .iter()
        .map(|line| {
            let prompt = line.trim_start();
            if prompt.starts_with(">>>") {
                format!("{}\\{prompt}", &line[..line.len() - prompt.len()])
            } else {
                line.clone()
            }
        })
        .collect();
    let mut body = text::join(&lines, indent).replace('\\', "\\\\");
    if body.contains("\"\"\"") || body.ends_with('"') {
        body = body.replace('"', "\\\"");
    }
    if lines.len() > 1 {
        body.push('\n');
        body.push_str(&" ".repeat(indent));
    }
    Escaped(format!("\"\"\"{body}\"\"\""))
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
            ("class", IdentifierKind::Variable, "class_"),
            ("self", IdentifierKind::Variable, "self_"),
            ("none", IdentifierKind::Type, "None_"),
            ("none", IdentifierKind::Variant, "NONE"),
            ("enum", IdentifierKind::Type, "Enum_"),
            ("enum", IdentifierKind::Variable, "enum"),
            ("type", IdentifierKind::Variable, "type"),
        ] {
            assert_eq!(identifier(text, kind).as_str(), expected);
        }
    }

    #[test]
    fn string_literals_escape_quotes_backslashes_and_invisible_characters() {
        assert_eq!(
            string_literal("\"a\\\n'{b}\0\u{202e}\u{e0041}é").as_str(),
            r#""\"a\\\n'{b}\x00\u202e\U000e0041é""#
        );
    }

    #[test]
    fn a_comment_does_not_declare_an_encoding() {
        assert_eq!(
            comment("-*- coding: latin-1 -*-\nx", 2).as_str(),
            "# -*- coding\\: latin-1 -*-\n  # x"
        );
    }

    #[test]
    fn docstrings_cannot_be_closed_by_their_text() {
        assert_eq!(docstring("a \"b\" \\n c", 0).as_str(), r#""""a "b" \\n c""""#);
        assert_eq!(docstring("say \"b\"", 0).as_str(), r#""""say \"b\"""""#);
        assert_eq!(docstring("a \"\"\" b", 0).as_str(), r#""""a \"\"\" b""""#);
        assert_eq!(docstring("trailing\\", 0).as_str(), r#""""trailing\\""""#);
    }

    #[test]
    fn docstrings_are_indented_and_have_no_doctest() {
        assert_eq!(
            docstring("one\n\n  >>> two()", 4).as_str(),
            "\"\"\"one\n\n      \\\\>>> two()\n    \"\"\""
        );
    }
}
