//! Names for things the spec leaves unnamed.

use std::collections::HashSet;

use heck::ToUpperCamelCase;

/// Stands in for a name that has no letters or digits.
const FALLBACK: &str = "Value";

/// `text` as one `PascalCase` segment of a synthesised name. Never empty.
pub(super) fn pascal(text: &str) -> String {
    let name = text.to_upper_camel_case();
    if name.is_empty() { FALLBACK.to_owned() } else { name }
}

/// Hands out names that differ in more than case and separators, because back ends convert the case.
#[derive(Debug, Default)]
pub(super) struct NamePool {
    taken: HashSet<String>,
}

impl NamePool {
    /// Mark `name` as used. Returns `false` when an equivalent name already was.
    pub(super) fn reserve(&mut self, name: &str) -> bool {
        self.taken.insert(Self::key(name))
    }

    /// `candidate`, or `candidate` with the first free numeric suffix from 2.
    pub(super) fn claim(&mut self, candidate: &str) -> String {
        let mut name = candidate.to_owned();
        let mut suffix = 2_u32;
        while !self.reserve(&name) {
            name = format!("{candidate}{suffix}");
            suffix += 1;
        }
        name
    }

    /// Give back a claimed name that turned out not to be needed.
    pub(super) fn release(&mut self, name: &str) {
        self.taken.remove(&Self::key(name));
    }

    fn key(name: &str) -> String {
        pascal(name).to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_numbers_names_that_differ_only_in_case_or_separators() {
        let mut names = NamePool::default();
        assert!(names.reserve("user-role"));
        assert_eq!(names.claim("UserRole"), "UserRole2");
        assert_eq!(names.claim("UserRole"), "UserRole3");
    }

    #[test]
    fn release_makes_a_name_available_again() {
        let mut names = NamePool::default();
        let name = names.claim("Pet");
        names.release(&name);
        assert_eq!(names.claim("Pet"), "Pet");
    }

    #[test]
    fn pascal_never_returns_an_empty_name() {
        assert_eq!(pascal("$"), "Value");
        assert_eq!(pascal("pet_store"), "PetStore");
    }
}
