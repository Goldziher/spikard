//! Text that must not appear in logs, debug output or serialized configuration.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use std::fmt;
use zeroize::Zeroize;

/// What debug output shows in place of a secret.
pub(crate) const REDACTED: &str = "[redacted]";

/// A secret string, such as an API key.
///
/// `Debug` prints a placeholder, and the type implements neither `Display` nor `Serialize`, so a
/// configuration that holds one cannot print or serialize it by accident. The memory is overwritten
/// when the value is dropped. [`SecretString::expose_secret`] is the only way to read the text.
///
/// `PartialEq` is absent on purpose: `==` on strings takes a time that depends on the content.
///
/// ```
/// use spikard_core::SecretString;
///
/// let secret = SecretString::from("s3cr3t");
/// assert_eq!(format!("{secret:?}"), "SecretString([redacted])");
/// assert_eq!(secret.expose_secret(), "s3cr3t");
/// ```
// ~keep The field is a `String`, not `Zeroizing<String>`: alef 1.0.3 accepts `transparent_string` only on that type.
#[derive(Clone, Default)]
#[cfg_attr(alef, alef(transparent_string(from = "from_plain", into = "into_plain")))]
#[non_exhaustive]
pub struct SecretString(String);

impl SecretString {
    /// Wrap plain text.
    #[must_use]
    pub const fn from_plain(value: String) -> Self {
        Self(value)
    }

    /// Read the secret.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    /// Unwrap the plain text, for the generated bindings.
    // ~keep Not `doc(hidden)`: alef 1.0.3 rejects a hidden method as the conversion of a transparent string.
    #[must_use]
    pub fn into_plain(mut self) -> String {
        std::mem::take(&mut self.0)
    }

    /// Length of the secret in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the secret is the empty string.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretString({REDACTED})")
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::from_plain(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::from_plain(value.to_owned())
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_plain(deserializer).map(Self::from_plain)
    }
}

/// Read the text of a secret. The error for another type does not quote the value.
// ~keep serde puts the received value in a type error: `invalid type: integer 1234, expected a string`.
pub(crate) fn deserialize_plain<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    String::deserialize(deserializer).map_err(|_| D::Error::custom("invalid secret, expected a string"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_does_not_contain_the_secret() {
        let secret = SecretString::from("do-not-print");
        assert_eq!(format!("{secret:?}"), "SecretString([redacted])");
        assert_eq!(format!("{:#?}", vec![secret]), "[\n    SecretString([redacted]),\n]");
    }

    #[test]
    fn plain_text_round_trips_through_the_binding_conversions() {
        let secret = SecretString::from_plain("clé".to_string());
        assert_eq!(secret.expose_secret(), "clé");
        assert_eq!(secret.len(), 4);
        assert!(!secret.is_empty());
        assert_eq!(secret.into_plain(), "clé");
    }

    #[test]
    fn deserializes_from_a_json_string() {
        let secret: SecretString = serde_json::from_str(r#""s3cr3t""#).unwrap();
        assert_eq!(secret.expose_secret(), "s3cr3t");
    }

    #[test]
    fn an_error_for_another_type_does_not_quote_the_value() {
        for value in ["12345678", "[12345678]"] {
            let error = serde_json::from_str::<SecretString>(value).unwrap_err().to_string();
            assert!(error.starts_with("invalid secret, expected a string"), "{error}");
            assert!(!error.contains("12345678"), "{error}");
        }
    }
}
