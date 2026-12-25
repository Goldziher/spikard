//! How a string from a spec is written into source code, one module per target language.
//!
//! Names, descriptions, enum values, defaults and examples are untrusted text. Back ends and
//! templates write them only through the four helpers every language module has:
//!
//! | Helper | Writes |
//! | --- | --- |
//! | `identifier` | a name in the language's naming convention that is not a reserved word |
//! | `string_literal` | a quoted literal, quotes included, that evaluates to exactly the text |
//! | `comment` | line comments, markers included |
//! | `docstring` | the language's documentation comment or string, delimiters included |
//!
//! Each returns [`Escaped`]. Templates get the helpers as filters from
//! [`render::environment`](crate::render::environment), which refuses to print any other string.
//!
//! # Identifiers
//!
//! Identifiers are ASCII. The languages, and versions of one language, disagree on which other
//! characters a name may contain, and names that look alike can differ. A non-ASCII letter becomes
//! `u` and its code point (`größe` is `gr_u00f6_u00df_e`), punctuation separates words, and a name
//! that would start with a digit gets an `n`. Distinct spec names can therefore become the same
//! identifier: allocate the names of one namespace through a [`Scope`]. The generated code must keep
//! the name on the wire separately, as a string literal.
//!
//! # Comments and docstrings
//!
//! These keep the words, not every byte. Invisible characters, such as those that reverse the text
//! direction, become U+FFFD. Text that a tool would act on is defused with a backslash: a source
//! encoding declaration, a documentation tag, a `@ts-` directive or a doctest prompt. `indent` is
//! the column of the first line; the helpers indent the lines after it.

mod names;
mod text;

pub mod elixir;
pub mod php;
pub mod python;
pub mod ruby;
pub mod rust;
pub mod typescript;

use std::fmt;

use minijinja::Value;
use serde::{Serialize, Serializer};

pub use names::Scope;

pub(crate) use names::spell_out;

use names::Naming;

/// A language code is generated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Ruby,
    Php,
    Elixir,
}

impl Language {
    pub const ALL: [Self; 6] = [
        Self::Rust,
        Self::Python,
        Self::TypeScript,
        Self::Ruby,
        Self::Php,
        Self::Elixir,
    ];

    /// The language in lower case, such as `typescript`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Ruby => "ruby",
            Self::Php => "php",
            Self::Elixir => "elixir",
        }
    }

    /// `text` as a name for a declaration of `kind`. Use a [`Scope`] to keep names apart.
    #[must_use]
    pub fn identifier(self, text: &str, kind: IdentifierKind) -> Escaped {
        self.naming().identifier(text, kind, None)
    }

    /// `text` unchanged, when it is one ASCII word. It can still be a keyword, so it is for positions
    /// that allow those, such as an object key. Use [`Scope::claim_exact`] for a declaration.
    #[must_use]
    pub fn word(self, text: &str) -> Option<Escaped> {
        let mut characters = text.chars();
        let starts = characters
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
        (starts && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_')).then(|| Escaped(text.to_owned()))
    }

    /// `text` as a string literal, with its quotes.
    #[must_use]
    pub fn string_literal(self, text: &str) -> Escaped {
        match self {
            Self::Rust => rust::string_literal(text),
            Self::Python => python::string_literal(text),
            Self::TypeScript => typescript::string_literal(text),
            Self::Ruby => ruby::string_literal(text),
            Self::Php => php::string_literal(text),
            Self::Elixir => elixir::string_literal(text),
        }
    }

    /// `text` as line comments that start at column `indent`.
    #[must_use]
    pub fn comment(self, text: &str, indent: usize) -> Escaped {
        match self {
            Self::Rust => rust::comment(text, indent),
            Self::Python => python::comment(text, indent),
            Self::TypeScript => typescript::comment(text, indent),
            Self::Ruby => ruby::comment(text, indent),
            Self::Php => php::comment(text, indent),
            Self::Elixir => elixir::comment(text, indent),
        }
    }

    /// `text` as documentation that starts at column `indent`.
    #[must_use]
    pub fn docstring(self, text: &str, indent: usize) -> Escaped {
        match self {
            Self::Rust => rust::docstring(text, indent),
            Self::Python => python::docstring(text, indent),
            Self::TypeScript => typescript::docstring(text, indent),
            Self::Ruby => ruby::docstring(text, indent),
            Self::Php => php::docstring(text, indent),
            Self::Elixir => elixir::docstring(text, indent),
        }
    }

    const fn naming(self) -> &'static Naming {
        match self {
            Self::Rust => &rust::NAMING,
            Self::Python => &python::NAMING,
            Self::TypeScript => &typescript::NAMING,
            Self::Ruby => &ruby::NAMING,
            Self::Php => &php::NAMING,
            Self::Elixir => &elixir::NAMING,
        }
    }
}

/// What an identifier names. It decides the case, and which words are reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdentifierKind {
    /// A class, struct, interface or module.
    Type,
    /// A function or method.
    Function,
    /// A field, property, parameter or local variable. PHP writes the `$` in the template.
    Variable,
    Constant,
    /// A member of an enum. An atom in Elixir, where the template writes the `:`.
    Variant,
}

impl IdentifierKind {
    /// The kind a template calls `name`: `type`, `function`, `variable`, `constant` or `variant`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "type" => Self::Type,
            "function" => Self::Function,
            "variable" => Self::Variable,
            "constant" => Self::Constant,
            "variant" => Self::Variant,
            _ => return None,
        })
    }
}

/// Source code produced by one of the helpers, safe to write in the context it was made for.
///
/// It stays marked as safe when it is passed to a template, on its own or inside a serialised
/// context. It cannot be a field of a `#[serde(flatten)]` struct there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Escaped(String);

impl Escaped {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Escaped {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Escaped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<Escaped> for Value {
    fn from(escaped: Escaped) -> Self {
        Self::from_safe_string(escaped.0)
    }
}

impl Serialize for Escaped {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Value::from(self.clone()).serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::{IdentifierKind, Language};

    const KINDS: [IdentifierKind; 5] = [
        IdentifierKind::Type,
        IdentifierKind::Function,
        IdentifierKind::Variable,
        IdentifierKind::Constant,
        IdentifierKind::Variant,
    ];

    #[test]
    fn every_language_makes_an_ascii_name_from_any_text() {
        for language in Language::ALL {
            for text in ["", " ", "$", "é", "名前", "😀", "1", "_1", "a\nb", "\0", "\u{202e}x"] {
                for kind in KINDS {
                    let name = language.identifier(text, kind);
                    let name = name.as_str();
                    let mut characters = name.chars();
                    assert!(
                        characters.next().is_some_and(|first| first.is_ascii_alphabetic())
                            && characters.all(|rest| rest.is_ascii_alphanumeric() || rest == '_'),
                        "{language:?} {kind:?} {text:?}: {name}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_word_is_kept_or_refused() {
        for language in Language::ALL {
            for text in ["a", "_a", "class", "createdAt", "A1"] {
                assert_eq!(language.word(text).expect(text).as_str(), text);
            }
            for text in ["", "1a", "a-b", "a b", "é", "a\n", "a\""] {
                assert_eq!(language.word(text), None, "{text:?}");
            }
        }
    }

    #[test]
    fn literals_and_comments_contain_no_invisible_characters() {
        let text = "a\0b\u{1b}c\u{7f}d\u{85}e\u{2028}f\u{202e}g\u{2066}h\u{feff}i\u{200b}j\u{e0041}k\rl";
        for language in Language::ALL {
            for source in [
                language.string_literal(text),
                language.comment(text, 0),
                language.docstring(text, 0),
            ] {
                let invisible = |character: char| {
                    (character.is_control() && character != '\n')
                        || matches!(character, '\u{2000}'..='\u{206f}' | '\u{feff}' | '\u{e0041}')
                };
                assert!(!source.as_str().contains(invisible), "{language:?}: {source:?}");
            }
        }
    }

    #[test]
    fn literals_stay_on_one_line() {
        for language in Language::ALL {
            assert_eq!(language.string_literal("a\r\n\tb").as_str(), "\"a\\r\\n\\tb\"");
        }
    }

    #[test]
    fn empty_text_still_makes_a_complete_comment() {
        let comments = Language::ALL.map(|language| language.comment("\n \n", 2).to_string());
        assert_eq!(comments, ["//", "#", "//", "#", "//", "#"]);
        let docstrings = Language::ALL.map(|language| language.docstring("", 2).to_string());
        assert_eq!(
            docstrings,
            ["///", "\"\"\"\"\"\"", "/** */", "#", "/** */", "\"\"\"\n  \"\"\""]
        );
    }
}
