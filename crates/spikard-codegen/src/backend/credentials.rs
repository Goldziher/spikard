//! Credentials that pass the checks of the runtime in a generated test. No application accepts them.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use sha2::Sha256;

/// The secret that signs the tokens. HS256 needs at least 32 bytes.
pub(super) const SECRET: &str = "a-test-secret-of-at-least-32-bytes";
/// The only API key that is accepted.
pub(super) const KEY: &str = "a-test-key";

/// The start of the year 2100, so that the output does not depend on the time.
const EXPIRES_AT: u32 = 4_102_444_800;

/// An `Authorization` header with a token for `roles` that is signed with [`SECRET`].
pub(super) fn bearer(roles: &[String]) -> Option<String> {
    // The order of the members is part of the output, so the objects are written as text.
    let claims = format!(r#"{{"sub":"tester","exp":{EXPIRES_AT},"roles":{}}}"#, json!(roles));
    let unsigned = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(claims)
    );
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes()).ok()?;
    mac.update(unsigned.as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Some(format!("Bearer {unsigned}.{signature}"))
}

#[cfg(test)]
mod tests {
    use super::bearer;

    /// `security_wiring` in `spikard-cli` sends the same tokens to the runtime.
    #[test]
    fn a_token_names_its_roles() {
        for (roles, expected) in [
            (
                &[][..],
                "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ0ZXN0ZXIiLCJleHAiOjQxMDI0NDQ4MDAsInJvbGVzIjpbXX0.BXug4xJetPYA4PNQNsl_2dTGyEBYdJ5Gr20k-LpHiBg",
            ),
            (
                &["admin".to_owned()][..],
                "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ0ZXN0ZXIiLCJleHAiOjQxMDI0NDQ4MDAsInJvbGVzIjpbImFkbWluIl19.sDHHIKMT7fBp2WBxnedJq0CIO8DOWgO4Hy_hKQ6kFvc",
            ),
        ] {
            assert_eq!(bearer(roles).as_deref(), Some(expected));
        }
    }
}
