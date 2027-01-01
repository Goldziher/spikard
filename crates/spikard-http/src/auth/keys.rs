//! The key of a JWT configuration.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::jwk::{AlgorithmParameters, Jwk};
use jsonwebtoken::{Algorithm, AlgorithmFamily, DecodingKey};
use std::sync::Arc;

#[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
use super::jwks::JwksCache;
use super::jwt::JwtRejection;
use crate::{ConfigError, JwtAlgorithm, JwtKeySource};

/// Shortest HMAC secret that the server accepts, in bytes.
const MIN_HMAC_SECRET_BYTES: usize = 32;
/// Shortest RSA modulus that RFC 7518, section 3.3, allows, in bits.
const MIN_RSA_BITS: usize = 2048;
/// Length of an Ed25519 public key, in bytes.
const ED25519_KEY_BYTES: usize = 32;

/// The key or keys that verify the tokens of one configuration.
#[derive(Debug)]
pub(super) enum KeyProvider {
    /// One key from the configuration.
    Static(Arc<DecodingKey>),
    /// Keys from a JSON Web Key Set.
    #[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
    Jwks(JwksCache),
}

impl KeyProvider {
    /// Check that a source can verify an algorithm, and prepare it. `field` is the path of the JWT setting.
    pub(super) fn new(field: &str, algorithm: Algorithm, source: Option<&JwtKeySource>) -> Result<Self, ConfigError> {
        match source {
            None => Err(unusable(
                field,
                algorithm,
                "set `key` to a shared secret, a public key or a JWKS URL",
            )),
            Some(JwtKeySource::Secret { secret }) => {
                hmac_key(field, algorithm, secret.expose_secret()).map(|key| Self::Static(Arc::new(key)))
            }
            Some(JwtKeySource::PublicKeyPem { pem }) => {
                public_key(field, algorithm, pem).map(|key| Self::Static(Arc::new(key)))
            }
            #[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
            Some(JwtKeySource::Jwks {
                url,
                cache_ttl_ms,
                min_refresh_interval_ms,
            }) => JwksCache::new(field, algorithm, url, *cache_ttl_ms, *min_refresh_interval_ms).map(Self::Jwks),
            #[cfg(not(all(feature = "jwks", not(target_arch = "wasm32"))))]
            Some(JwtKeySource::Jwks { .. }) => Err(unusable(
                field,
                algorithm,
                "this build cannot fetch a JWKS; enable the feature `jwks` of `spikard-http` on a native target",
            )),
            Some(_) => Err(unusable(field, algorithm, "this kind of key source is not supported")),
        }
    }

    /// Find the key for a token. The token is not verified yet.
    #[cfg_attr(
        not(all(feature = "jwks", not(target_arch = "wasm32"))),
        expect(
            clippy::unused_async,
            unused_variables,
            reason = "only a JWKS source reads the token and waits"
        )
    )]
    pub(super) async fn key_for(&self, token: &str) -> Result<Arc<DecodingKey>, JwtRejection> {
        match self {
            Self::Static(key) => Ok(Arc::clone(key)),
            #[cfg(all(feature = "jwks", not(target_arch = "wasm32")))]
            Self::Jwks(cache) => cache.key_for(token).await,
        }
    }
}

/// The library's value for a configured signature algorithm.
pub(super) const fn signature_algorithm(algorithm: JwtAlgorithm) -> Algorithm {
    match algorithm {
        JwtAlgorithm::Hs256 => Algorithm::HS256,
        JwtAlgorithm::Hs384 => Algorithm::HS384,
        JwtAlgorithm::Hs512 => Algorithm::HS512,
        JwtAlgorithm::Rs256 => Algorithm::RS256,
        JwtAlgorithm::Rs384 => Algorithm::RS384,
        JwtAlgorithm::Rs512 => Algorithm::RS512,
        JwtAlgorithm::Ps256 => Algorithm::PS256,
        JwtAlgorithm::Ps384 => Algorithm::PS384,
        JwtAlgorithm::Ps512 => Algorithm::PS512,
        JwtAlgorithm::Es256 => Algorithm::ES256,
        JwtAlgorithm::Es384 => Algorithm::ES384,
        JwtAlgorithm::EdDsa => Algorithm::EdDSA,
    }
}

/// The error for a key that cannot verify an algorithm.
pub(super) fn unusable(field: &str, algorithm: Algorithm, hint: &str) -> ConfigError {
    ConfigError::UnusableJwtKey {
        field: field.to_string(),
        algorithm: format!("{algorithm:?}"),
        hint: hint.to_string(),
    }
}

/// Build the key that verifies an HMAC signature.
fn hmac_key(field: &str, algorithm: Algorithm, secret: &str) -> Result<DecodingKey, ConfigError> {
    if algorithm.family() != AlgorithmFamily::Hmac {
        return Err(unusable(
            field,
            algorithm,
            "a shared secret cannot verify an asymmetric signature; use a public key or a JWKS URL, or HS256, HS384 or \
             HS512",
        ));
    }
    if secret.len() < MIN_HMAC_SECRET_BYTES {
        return Err(ConfigError::WeakSecret {
            field: format!("{field}.key.secret"),
            actual: secret.len(),
            minimum: MIN_HMAC_SECRET_BYTES,
        });
    }
    DecodingKey::from_secret(secret.as_bytes()).map_err(|_| unusable(field, algorithm, "set another secret"))
}

/// Build the key that verifies an asymmetric signature from the PEM text of a public key.
fn public_key(field: &str, algorithm: Algorithm, pem: &str) -> Result<DecodingKey, ConfigError> {
    let unusable = |hint: &str| unusable(field, algorithm, hint);

    // ~keep `DecodingKey` takes the PEM text of an RSA private key too, and then rejects every token.
    if !matches!(pem_label(pem), Some("PUBLIC KEY" | "RSA PUBLIC KEY")) {
        return Err(unusable(
            "the PEM text must have a `PUBLIC KEY` block; a private key or a certificate is not accepted",
        ));
    }
    let key = match algorithm.family() {
        AlgorithmFamily::Hmac => {
            return Err(unusable(
                "a public key cannot verify an HMAC signature; use a shared secret, or an RS, PS or ES algorithm or EdDSA",
            ));
        }
        AlgorithmFamily::Rsa => DecodingKey::from_rsa_pem(pem.as_bytes()),
        AlgorithmFamily::Ec => DecodingKey::from_ec_pem(pem.as_bytes()),
        AlgorithmFamily::Ed => DecodingKey::from_ed_pem(pem.as_bytes()),
    }
    .map_err(|_| unusable("the PEM text is not a public key for this algorithm"))?;
    check_public_key(algorithm, &key).map_err(unusable)?;
    Ok(key)
}

/// The label of the first block of a PEM text.
fn pem_label(pem: &str) -> Option<&str> {
    let (_, block) = pem.split_once("-----BEGIN ")?;
    block.split_once("-----").map(|(label, _)| label)
}

/// Check that a public key can verify an algorithm, before a token needs it.
pub(super) fn check_public_key(algorithm: Algorithm, key: &DecodingKey) -> Result<(), &'static str> {
    const WRONG_KEY: &str = "the key is not a public key for this algorithm";

    if algorithm.family() == AlgorithmFamily::Hmac || key.family() != algorithm.family() {
        return Err(WRONG_KEY);
    }
    match key.family() {
        AlgorithmFamily::Rsa => {
            if rsa_bits(key).ok_or(WRONG_KEY)? < MIN_RSA_BITS {
                return Err("the RSA key has fewer than 2048 bits");
            }
        }
        // ~keep The library slices the key without a length check, so a shorter one panics.
        AlgorithmFamily::Ed => {
            if key
                .try_get_as_bytes()
                .is_ok_and(|bytes| bytes.len() != ED25519_KEY_BYTES)
            {
                return Err(WRONG_KEY);
            }
        }
        AlgorithmFamily::Ec | AlgorithmFamily::Hmac => {}
    }
    // ~keep An empty signature is never valid; only a key that the algorithm cannot use is an error here.
    jsonwebtoken::crypto::verify("", b"", key, algorithm)
        .map(|_| ())
        .map_err(|_| WRONG_KEY)
}

/// The length of an RSA modulus.
fn rsa_bits(key: &DecodingKey) -> Option<usize> {
    let AlgorithmParameters::RSA(parameters) = Jwk::from_decoding_key(key, None).ok()?.algorithm else {
        return None;
    };
    let modulus = URL_SAFE_NO_PAD.decode(parameters.n).ok()?;
    let start = modulus.iter().position(|byte| *byte != 0)?;
    let unused_bits = usize::try_from(modulus.get(start)?.leading_zeros()).ok()?;
    Some((modulus.len() - start) * 8 - unused_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELD: &str = "server.jwt_auth";
    const RSA_PUBLIC: &str = include_str!("../../tests/data/jwt/rsa_public.pem");
    const RSA_PRIVATE: &str = include_str!("../../tests/data/jwt/rsa_private.pem");
    const RSA_1024_PUBLIC: &str = include_str!("../../tests/data/jwt/rsa_1024_public.pem");
    const EC_P256_PUBLIC: &str = include_str!("../../tests/data/jwt/ec_p256_public.pem");
    const EC_P384_PUBLIC: &str = include_str!("../../tests/data/jwt/ec_p384_public.pem");
    const ED25519_PUBLIC: &str = include_str!("../../tests/data/jwt/ed25519_public.pem");

    fn algorithm(name: &str) -> Algorithm {
        name.parse().expect(name)
    }

    #[test]
    fn every_hmac_algorithm_accepts_a_secret_of_the_minimum_length() {
        for algorithm in [Algorithm::HS256, Algorithm::HS384, Algorithm::HS512] {
            assert!(hmac_key(FIELD, algorithm, &"k".repeat(MIN_HMAC_SECRET_BYTES)).is_ok());
        }
    }

    #[test]
    fn an_asymmetric_algorithm_rejects_a_shared_secret() {
        for (name, expected) in [
            ("RS256", Algorithm::RS256),
            ("RS384", Algorithm::RS384),
            ("RS512", Algorithm::RS512),
            ("ES256", Algorithm::ES256),
            ("ES384", Algorithm::ES384),
            ("PS256", Algorithm::PS256),
            ("PS384", Algorithm::PS384),
            ("PS512", Algorithm::PS512),
            ("EdDSA", Algorithm::EdDSA),
        ] {
            let error = hmac_key(FIELD, expected, &"k".repeat(MIN_HMAC_SECRET_BYTES)).expect_err(name);
            assert!(
                matches!(&error, ConfigError::UnusableJwtKey { algorithm, .. } if algorithm == name),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_weak_secret_is_reported_without_its_value() {
        let error = hmac_key(FIELD, Algorithm::HS256, "MARKER").expect_err("too short");

        assert_eq!(
            error.to_string(),
            "server.jwt_auth.key.secret: the HMAC secret has 6 bytes; use at least 32 bytes"
        );
    }

    #[test]
    fn a_public_key_serves_the_algorithms_of_its_type_only() {
        let keys: [(&str, &[&str]); 4] = [
            (RSA_PUBLIC, &["RS256", "RS384", "RS512", "PS256", "PS384", "PS512"]),
            (EC_P256_PUBLIC, &["ES256"]),
            (EC_P384_PUBLIC, &["ES384"]),
            (ED25519_PUBLIC, &["EdDSA"]),
        ];

        for (pem, served) in keys {
            for name in [
                "HS256", "HS384", "HS512", "RS256", "RS384", "RS512", "PS256", "PS384", "PS512", "ES256", "ES384",
                "EdDSA",
            ] {
                let result = public_key(FIELD, algorithm(name), pem);

                assert_eq!(result.is_ok(), served.contains(&name), "{name} with {pem}: {result:?}");
            }
        }
    }

    #[test]
    fn a_pem_text_that_is_not_a_strong_public_key_is_unusable() {
        let truncated = "-----BEGIN PUBLIC KEY-----\nMFwwDQYJKoZIhvcNAQEB\n-----END PUBLIC KEY-----";

        for (pem, expected) in [
            ("", "`PUBLIC KEY` block"),
            ("not a key", "`PUBLIC KEY` block"),
            (RSA_PRIVATE, "`PUBLIC KEY` block"),
            (truncated, "not a public key for this algorithm"),
            (RSA_1024_PUBLIC, "fewer than 2048 bits"),
        ] {
            let error = public_key(FIELD, Algorithm::RS256, pem).expect_err(expected);

            assert!(
                matches!(&error, ConfigError::UnusableJwtKey { hint, .. } if hint.contains(expected)),
                "{error:?}"
            );
        }
    }

    #[test]
    fn a_configuration_without_a_key_is_unusable() {
        let error = KeyProvider::new(FIELD, Algorithm::HS256, None).expect_err("no key");

        assert_eq!(
            error.to_string(),
            "server.jwt_auth: algorithm HS256 has no usable key; set `key` to a shared secret, a public key or a JWKS URL"
        );
    }

    #[cfg(not(all(feature = "jwks", not(target_arch = "wasm32"))))]
    #[test]
    fn a_jwks_source_names_the_missing_feature() {
        let source = JwtKeySource::Jwks {
            url: "https://issuer.example.com/keys".to_string(),
            cache_ttl_ms: None,
            min_refresh_interval_ms: None,
        };

        let error = KeyProvider::new(FIELD, Algorithm::RS256, Some(&source)).expect_err("no feature");

        assert!(error.to_string().contains("enable the feature `jwks`"), "{error}");
    }
}
