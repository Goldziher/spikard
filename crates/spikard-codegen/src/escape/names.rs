//! Identifier conversion shared by the language modules.

use std::collections::HashSet;
use std::fmt::Write as _;

use heck::{ToLowerCamelCase, ToShoutySnakeCase, ToSnakeCase, ToUpperCamelCase};

use super::{Escaped, IdentifierKind, Language};

/// Stands in for a name that has no letters or digits.
const FALLBACK: &str = "value";

/// The naming rules of one language.
pub(super) struct Naming {
    pub(super) case: fn(IdentifierKind) -> Case,
    /// Whether a declaration of this kind cannot have the name, or would hide something that
    /// generated code relies on.
    pub(super) is_reserved: fn(&str, IdentifierKind) -> bool,
    /// Turns a reserved name into one that is not.
    pub(super) rename: fn(&str) -> String,
}

impl Naming {
    /// `text` as an identifier, followed by `number` if there is one.
    pub(super) fn identifier(&self, text: &str, kind: IdentifierKind, number: Option<u32>) -> Escaped {
        let mut name = (self.case)(kind).apply(text);
        if let Some(number) = number {
            name.push_str(&number.to_string());
        }
        if (self.is_reserved)(&name, kind) {
            name = (self.rename)(&name);
        }
        Escaped(name)
    }
}

/// `name_`. Conversion drops trailing underscores, so this cannot be a converted name.
pub(super) fn with_underscore(name: &str) -> String {
    format!("{name}_")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    /// `UserId`
    Pascal,
    /// `userId`
    Camel,
    /// `user_id`
    Snake,
    /// `USER_ID`
    Screaming,
}

impl Case {
    /// `text` as ASCII letters, digits and underscores, starting with a letter.
    fn apply(self, text: &str) -> String {
        let mut name = self.convert(&spell_out(text));
        if name.is_empty() {
            name = self.convert(FALLBACK);
        }
        if name.starts_with(|first: char| first.is_ascii_digit()) {
            name.insert(
                0,
                match self {
                    Self::Pascal | Self::Screaming => 'N',
                    Self::Camel | Self::Snake => 'n',
                },
            );
        }
        name
    }

    fn convert(self, text: &str) -> String {
        match self {
            Self::Pascal => text.to_upper_camel_case(),
            Self::Camel => text.to_lower_camel_case(),
            Self::Snake => text.to_snake_case(),
            Self::Screaming => text.to_shouty_snake_case(),
        }
    }
}

/// `text` in ASCII: a non-ASCII letter or digit becomes a word with its code point, and any other
/// non-ASCII character a space.
pub fn spell_out(text: &str) -> String {
    let mut ascii = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii() {
            ascii.push(character);
        } else if character.is_alphanumeric() {
            // Writing to a `String` cannot fail.
            let _ = write!(ascii, " u{:04x} ", u32::from(character));
        } else {
            ascii.push(' ');
        }
    }
    ascii
}

/// Hands out identifiers that are unique within one namespace of the generated code, such as the
/// types of a module or the fields of a struct.
///
/// Names that differ only in case count as equal: PHP does not distinguish them for classes and
/// functions, and neither do some file systems. Identifiers depend on the order of the claims, so
/// claim in document order.
#[derive(Debug, Clone)]
pub struct Scope {
    language: Language,
    taken: HashSet<String>,
}

impl Scope {
    #[must_use]
    pub fn new(language: Language) -> Self {
        Self {
            language,
            taken: HashSet::new(),
        }
    }

    /// Keep `name` free for the template, which declares or imports it itself.
    pub fn reserve(&mut self, name: &str) {
        self.taken.insert(name.to_ascii_lowercase());
    }

    /// `text` as an identifier, with the first free number from 2 if the name is taken.
    pub fn claim(&mut self, text: &str, kind: IdentifierKind) -> Escaped {
        let mut number = None;
        loop {
            let name = self.language.naming().identifier(text, kind, number);
            if self.taken.insert(name.as_str().to_ascii_lowercase()) {
                return name;
            }
            number = Some(number.map_or(2, |number| number + 1));
        }
    }

    /// `text` itself, for a name that is also the name on the wire. `None` when it is not a valid
    /// identifier, is reserved or is taken.
    pub fn claim_exact(&mut self, text: &str, kind: IdentifierKind) -> Option<Escaped> {
        let name = self.language.word(text)?;
        let free = !(self.language.naming().is_reserved)(text, kind) && self.taken.insert(text.to_ascii_lowercase());
        free.then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::{Case, Scope};
    use crate::escape::{IdentifierKind, Language};

    #[test]
    fn a_name_is_ascii_and_starts_with_a_letter() {
        for (text, snake, pascal) in [
            ("userId", "user_id", "UserId"),
            ("user-id", "user_id", "UserId"),
            ("  user..id! ", "user_id", "UserId"),
            ("HTTPServer", "http_server", "HttpServer"),
            ("2fa_code", "n2fa_code", "N2faCode"),
            ("größe", "gr_u00f6_u00df_e", "GrU00f6U00dfE"),
            ("名", "u540d", "U540d"),
            ("a\u{202e}b", "a_b", "AB"),
            ("😀", "value", "Value"),
            ("$", "value", "Value"),
            ("", "value", "Value"),
        ] {
            assert_eq!(Case::Snake.apply(text), snake, "{text:?}");
            assert_eq!(Case::Pascal.apply(text), pascal, "{text:?}");
        }
        assert_eq!(Case::Camel.apply("user-id"), "userId");
        assert_eq!(Case::Camel.apply("2fa_code"), "n2faCode");
        assert_eq!(Case::Screaming.apply("user-id"), "USER_ID");
        assert_eq!(Case::Screaming.apply("2fa_code"), "N2FA_CODE");
    }

    #[test]
    fn equal_identifiers_are_numbered() {
        let mut scope = Scope::new(Language::Python);
        let mut claim = |text: &str| scope.claim(text, IdentifierKind::Variable).to_string();
        assert_eq!(claim("user-id"), "user_id");
        assert_eq!(claim("userId"), "user_id2");
        assert_eq!(claim("user_id"), "user_id3");
        assert_eq!(claim("class"), "class_");
        assert_eq!(claim("Class"), "class2");
    }

    #[test]
    fn identifiers_that_differ_only_in_case_are_numbered() {
        let mut scope = Scope::new(Language::Php);
        assert_eq!(scope.claim("foobar", IdentifierKind::Type).as_str(), "Foobar");
        assert_eq!(scope.claim("fooBar", IdentifierKind::Type).as_str(), "FooBar2");
    }

    #[test]
    fn a_reserved_name_is_not_handed_out() {
        let mut scope = Scope::new(Language::TypeScript);
        scope.reserve("Client");
        assert_eq!(scope.claim("client", IdentifierKind::Type).as_str(), "Client2");
    }

    #[test]
    fn an_exact_name_is_never_changed() {
        let mut scope = Scope::new(Language::Python);
        let mut claim = |text: &str| {
            scope
                .claim_exact(text, IdentifierKind::Variable)
                .map(|name| name.to_string())
        };
        assert_eq!(claim("createdAt").as_deref(), Some("createdAt"));
        assert_eq!(claim("createdAt"), None);
        assert_eq!(claim("page-size"), None);
        assert_eq!(claim("class"), None);
    }
}
