//! Rewrites of alef's WebAssembly crate, `crates/spikard-wasm`.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use anyhow::Result;
use std::path::Path;

const LIB: &str = "crates/spikard-wasm/src/lib.rs";

/// How alef turns the key of a core `JwtConfig` into a JavaScript value, and the text that keeps the
/// shared secret in it. The JSON-compatible serializer writes a plain object and not a `Map`.
const ALEF_JWT_KEY: &str = "key: val.key.as_ref().and_then(|v| serde_wasm_bindgen::to_value(v).ok()),";
const JWT_KEY: &str = "key: val.key.as_ref().and_then(|v| {
                serde::Serialize::serialize(&v.expose_json(), &serde_wasm_bindgen::Serializer::json_compatible()).ok()
            }),";

/// Keep the shared secret in the JavaScript form of a `JwtConfig`, which serialization leaves out.
///
/// Without it the key does not convert back to the core type.
///
/// # Errors
///
/// Returns an error if `lib.rs` no longer converts the key that way.
pub fn expose_jwt_secret(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(files, Path::new(LIB), ALEF_JWT_KEY, JWT_KEY, 1)
}

/// Name each type by a crate that `spikard-wasm` depends on.
///
/// alef names some types through the `spikard` facade, which this crate cannot depend on: the facade
/// does not build for `wasm32` (xberg-io/alef#1429).
///
/// # Errors
///
/// Returns an error if alef output no longer names those types that way.
pub fn name_reachable_crates(files: &mut [GeneratedFile]) -> Result<()> {
    let lib = Path::new(LIB);
    replace_exactly(
        files,
        lib,
        "spikard::secret::SecretString",
        "spikard_core::SecretString",
        2,
    )?;
    replace_exactly(files, lib, "<spikard::", "<spikard_http::", 3)
}

#[cfg(test)]
mod tests {
    use super::{ALEF_JWT_KEY, JWT_KEY, LIB, expose_jwt_secret};
    use alef::core::backend::GeneratedFile;

    #[test]
    fn the_javascript_form_of_a_jwt_key_keeps_the_secret() {
        let library = |content: &str| {
            [GeneratedFile {
                path: LIB.into(),
                content: content.to_owned(),
                generated_header: false,
            }]
        };
        let mut files = library(ALEF_JWT_KEY);
        expose_jwt_secret(&mut files).unwrap();
        assert_eq!(files[0].content, JWT_KEY);
        assert!(expose_jwt_secret(&mut library("fn other() {}")).is_err());
    }
}
