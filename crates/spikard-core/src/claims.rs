//! The verified identity of a caller.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// The claims of a verified JSON Web Token
///
/// The server attaches them to a request after it checked the signature, the audience, the issuer and the
/// expiration of the token. [`RequestData::claims`](crate::RequestData::claims) returns them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Claims {
    /// Subject: who the token was issued to
    pub sub: String,
    /// Expiration time, in seconds since the Unix epoch
    pub exp: usize,
    /// Time of issue, in seconds since the Unix epoch
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iat: Option<usize>,
    /// Time before which the token is not valid, in seconds since the Unix epoch
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nbf: Option<usize>,
    /// Audiences; a token may carry one string or a list
    #[serde(default, deserialize_with = "one_or_many", skip_serializing_if = "Vec::is_empty")]
    pub aud: Vec<String>,
    /// Issuer
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iss: Option<String>,
    /// Roles granted to the caller, checked against the roles that a route requires
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    /// OAuth-style scopes granted to the caller, checked against the scopes that a route requires
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// Permissions granted to the caller, checked against the permissions that a route requires
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<String>,
    /// Every other claim of the token
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Claims {
    /// Create claims with a subject and an expiration time; every other field is empty.
    #[must_use]
    pub fn new(sub: impl Into<String>, exp: usize) -> Self {
        Self {
            sub: sub.into(),
            exp,
            iat: None,
            nbf: None,
            aud: Vec::new(),
            iss: None,
            roles: Vec::new(),
            scopes: Vec::new(),
            permissions: Vec::new(),
            extra: Map::new(),
        }
    }
}

fn one_or_many<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }

    Ok(match Option::<OneOrMany>::deserialize(deserializer)? {
        None => Vec::new(),
        Some(OneOrMany::One(value)) => vec![value],
        Some(OneOrMany::Many(values)) => values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: Value) -> Claims {
        serde_json::from_value(value).expect("the claims are valid")
    }

    #[test]
    fn the_audience_may_be_a_string_or_a_list() {
        assert_eq!(parse(json!({"sub": "u", "exp": 1, "aud": "api"})).aud, ["api"]);
        assert_eq!(parse(json!({"sub": "u", "exp": 1, "aud": ["a", "b"]})).aud, ["a", "b"]);
        assert!(parse(json!({"sub": "u", "exp": 1, "aud": null})).aud.is_empty());
        assert!(parse(json!({"sub": "u", "exp": 1})).aud.is_empty());
    }

    #[test]
    fn unknown_claims_are_kept() {
        let claims = parse(json!({"sub": "u", "exp": 1, "roles": ["admin"], "tenant": {"id": 7}}));

        assert_eq!(claims.roles, ["admin"]);
        assert_eq!(claims.extra.get("tenant"), Some(&json!({"id": 7})));
        assert_eq!(claims.extra.len(), 1);
    }

    #[test]
    fn serialized_claims_leave_out_what_the_token_did_not_carry() {
        let mut claims = Claims::new("u", 1);
        assert_eq!(serde_json::to_value(&claims).unwrap(), json!({"sub": "u", "exp": 1}));

        claims.aud = vec!["api".to_string()];
        claims.extra.insert("tenant".to_string(), json!("acme"));
        let value = serde_json::to_value(&claims).unwrap();
        assert_eq!(value, json!({"sub": "u", "exp": 1, "aud": ["api"], "tenant": "acme"}));
        assert_eq!(parse(value), claims);
    }

    #[test]
    fn a_token_without_a_subject_or_expiration_is_rejected() {
        assert!(serde_json::from_value::<Claims>(json!({"exp": 1})).is_err());
        assert!(serde_json::from_value::<Claims>(json!({"sub": "u"})).is_err());
    }
}
