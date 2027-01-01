//! Public keys from a JSON Web Key Set (RFC 7517), fetched on demand and cached.

use jsonwebtoken::jwk::{Jwk, KeyAlgorithm, KeyOperations, PublicKeyUse};
use jsonwebtoken::{Algorithm, AlgorithmFamily, DecodingKey, decode_header};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, OwnedMutexGuard};
use url::{Host, Url};

use super::jwt::JwtRejection;
use super::keys;
use crate::ConfigError;

/// How long fetched keys are used, unless the configuration has another value.
const DEFAULT_CACHE_TTL: Duration = Duration::from_mins(10);
/// Shortest time between two fetches, unless the configuration has another value.
const DEFAULT_MIN_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
/// Longest time for one fetch, from the name lookup to the last byte.
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);
/// Largest key set that is read, in bytes.
const MAX_KEY_SET_BYTES: u64 = 1024 * 1024;
const HTTP_OK: u16 = 200;

/// Why a key set could not be fetched.
#[derive(Debug, thiserror::Error)]
enum FetchError {
    #[error("the request failed: {0}")]
    Request(#[from] Box<ureq::Error>),
    /// Redirects are not followed, so a redirect ends here too.
    #[error("the server answered with status {0}, not 200")]
    Status(u16),
    #[error("the response is not a JSON Web Key Set: {0}")]
    Format(#[from] serde_json::Error),
}

type Keys = HashMap<String, Arc<DecodingKey>>;

/// The keys of the last successful fetch.
#[derive(Default)]
struct CachedKeys {
    by_id: Keys,
    fetched_at: Option<Instant>,
}

/// A key set and its cache. Requests share one fetch, and the time between two fetches has a lower bound, so a client
/// that invents key IDs cannot make the server send requests at will.
pub(super) struct JwksCache {
    set: Arc<KeySet>,
    /// The start of the last fetch. The lock is held during a fetch.
    last_fetch: Arc<Mutex<Option<Instant>>>,
}

struct KeySet {
    /// Path of the JWT setting, for the log.
    field: String,
    url: Url,
    agent: ureq::Agent,
    algorithm: Algorithm,
    ttl: Duration,
    min_refresh_interval: Duration,
    keys: RwLock<CachedKeys>,
}

impl fmt::Debug for JwksCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JwksCache")
            .field("url", &self.set.url.as_str())
            .field("algorithm", &self.set.algorithm)
            .finish_non_exhaustive()
    }
}

impl JwksCache {
    /// Check the settings of a key set. It is not fetched yet, so the server starts when the issuer is down.
    pub(super) fn new(
        field: &str,
        algorithm: Algorithm,
        url: &str,
        cache_ttl_ms: Option<u64>,
        min_refresh_interval_ms: Option<u64>,
    ) -> Result<Self, ConfigError> {
        if algorithm.family() == AlgorithmFamily::Hmac {
            return Err(keys::unusable(
                field,
                algorithm,
                "a JWKS has public keys, which cannot verify an HMAC signature; use a shared secret, or an RS, PS or ES \
                 algorithm or EdDSA",
            ));
        }
        let (url, is_loopback) = parse_url(field, url)?;
        let ttl = duration(field, "cache_ttl_ms", cache_ttl_ms, DEFAULT_CACHE_TTL)?;
        let min_refresh_interval = duration(
            field,
            "min_refresh_interval_ms",
            min_refresh_interval_ms,
            DEFAULT_MIN_REFRESH_INTERVAL,
        )?;

        let mut agent = ureq::Agent::config_builder()
            .https_only(!is_loopback)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(FETCH_TIMEOUT));
        if is_loopback {
            agent = agent.proxy(None);
        }

        Ok(Self {
            set: Arc::new(KeySet {
                field: field.to_string(),
                url,
                agent: agent.build().new_agent(),
                algorithm,
                ttl,
                min_refresh_interval,
                keys: RwLock::default(),
            }),
            last_fetch: Arc::default(),
        })
    }

    /// Find the key that the header of a token names.
    #[allow(
        clippy::significant_drop_tightening,
        reason = "the lock stays held until the fetch task owns it"
    )]
    pub(super) async fn key_for(&self, token: &str) -> Result<Arc<DecodingKey>, JwtRejection> {
        let header = decode_header(token).map_err(|error| JwtRejection::from(error.kind()))?;
        // ~keep Before the lookup, so that a token the server cannot accept does not cause a fetch.
        if header.alg != self.set.algorithm {
            return Err(JwtRejection::WrongAlgorithm);
        }
        let id = header.kid.ok_or(JwtRejection::MissingKeyId)?;

        let last_fetch = match self.set.find(&id) {
            Lookup::Current(key) => return Ok(key),
            // ~keep While another request fetches the set again, the old key is still good.
            Lookup::Old(key) => match Arc::clone(&self.last_fetch).try_lock_owned() {
                Ok(guard) => guard,
                Err(_) => return Ok(key),
            },
            Lookup::Missing => Arc::clone(&self.last_fetch).lock_owned().await,
        };
        // ~keep Another request may have fetched the key while this one waited for the lock.
        if let Lookup::Current(key) = self.set.find(&id) {
            return Ok(key);
        }
        let is_due = last_fetch.is_none_or(|start| start.elapsed() >= self.set.min_refresh_interval);
        if is_due {
            let set = Arc::clone(&self.set);
            // ~keep The task owns the lock and stores the keys, so it completes when the client disconnects.
            let fetch = tokio::task::spawn_blocking(move || set.refresh(last_fetch));
            if let Err(error) = fetch.await {
                tracing::error!(setting = %self.set.field, %error, "the JWKS fetch did not complete");
            }
        }
        match self.set.find(&id) {
            Lookup::Current(key) | Lookup::Old(key) => Ok(key),
            Lookup::Missing => Err(JwtRejection::UnknownKeyId),
        }
    }
}

/// What the cache has for a key ID.
enum Lookup {
    /// A key from a set that is not older than the TTL.
    Current(Arc<DecodingKey>),
    /// A key from an older set.
    Old(Arc<DecodingKey>),
    Missing,
}

impl KeySet {
    fn find(&self, id: &str) -> Lookup {
        let keys = self.keys.read().unwrap_or_else(PoisonError::into_inner);
        let key = keys.by_id.get(id).cloned();
        let is_current = keys.fetched_at.is_some_and(|time| time.elapsed() < self.ttl);
        drop(keys);
        match key {
            Some(key) if is_current => Lookup::Current(key),
            Some(key) => Lookup::Old(key),
            None => Lookup::Missing,
        }
    }

    /// Fetch the set and replace the keys. A failed fetch keeps the keys of the last one.
    fn refresh(&self, mut last_fetch: OwnedMutexGuard<Option<Instant>>) {
        *last_fetch = Some(Instant::now());
        match self.fetch() {
            Ok(by_id) => {
                if by_id.is_empty() {
                    tracing::warn!(
                        setting = %self.field,
                        algorithm = ?self.algorithm,
                        "the JWKS has no usable key; every token is rejected"
                    );
                }
                *self.keys.write().unwrap_or_else(PoisonError::into_inner) = CachedKeys {
                    by_id,
                    fetched_at: Some(Instant::now()),
                };
            }
            Err(error) => {
                tracing::error!(setting = %self.field, %error, "could not fetch the JWKS; the last keys stay in use");
            }
        }
        // ~keep Released only now: a waiting request must find the new keys.
        drop(last_fetch);
    }

    fn fetch(&self) -> Result<Keys, FetchError> {
        let mut response = self
            .agent
            .get(self.url.as_str())
            .header("accept", "application/jwk-set+json, application/json")
            .call()
            .map_err(Box::new)?;
        let status = response.status().as_u16();
        if status != HTTP_OK {
            return Err(FetchError::Status(status));
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_KEY_SET_BYTES)
            .read_to_vec()
            .map_err(Box::new)?;
        Ok(parse_keys(&body, self.algorithm)?)
    }
}

/// Read the keys of a set that can verify the algorithm. RFC 7517, section 5, says to ignore the others.
fn parse_keys(body: &[u8], algorithm: Algorithm) -> Result<Keys, serde_json::Error> {
    #[derive(Deserialize)]
    struct Document {
        keys: Vec<serde_json::Value>,
    }

    let document: Document = serde_json::from_slice(body)?;
    let mut keys = Keys::new();
    for (id, key) in document
        .keys
        .into_iter()
        .filter_map(|value| usable_key(value, algorithm))
    {
        keys.entry(id).or_insert_with(|| Arc::new(key));
    }
    Ok(keys)
}

fn usable_key(value: serde_json::Value, algorithm: Algorithm) -> Option<(String, DecodingKey)> {
    let jwk: Jwk = serde_json::from_value(value).ok()?;
    let common = &jwk.common;
    let is_for_signatures = common
        .public_key_use
        .as_ref()
        .is_none_or(|usage| *usage == PublicKeyUse::Signature)
        && common
            .key_operations
            .as_ref()
            .is_none_or(|operations| operations.contains(&KeyOperations::Verify));
    let is_for_algorithm = common
        .key_algorithm
        .is_none_or(|name| name == KeyAlgorithm::from(algorithm));
    if !(is_for_signatures && is_for_algorithm) {
        return None;
    }
    let key = DecodingKey::from_jwk(&jwk).ok()?;
    keys::check_public_key(algorithm, &key).ok()?;
    Some((jwk.common.key_id?, key))
}

/// Parse the address of a key set, and tell whether it is a loopback address.
fn parse_url(field: &str, value: &str) -> Result<(Url, bool), ConfigError> {
    let invalid = |reason: String| ConfigError::InvalidValue {
        field: format!("{field}.key.url"),
        reason,
    };

    let url = Url::parse(value).map_err(|error| invalid(format!("the value is not a URL: {error}")))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("credentials in the URL are not supported".to_string()));
    }
    let is_loopback = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    };
    match url.scheme() {
        "https" => Ok((url, is_loopback)),
        "http" if is_loopback => Ok((url, true)),
        _ => Err(invalid(
            "use `https`; `http` is accepted for a loopback address only".to_string(),
        )),
    }
}

fn duration(field: &str, name: &str, value: Option<u64>, default: Duration) -> Result<Duration, ConfigError> {
    match value {
        Some(0) => Err(ConfigError::InvalidValue {
            field: format!("{field}.key.{name}"),
            reason: "use at least 1".to_string(),
        }),
        Some(milliseconds) => Ok(Duration::from_millis(milliseconds)),
        None => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::EncodingKey;
    use serde_json::{Value, json};

    const FIELD: &str = "server.jwt_auth";
    const EC_PRIVATE: &[u8] = include_bytes!("../../tests/data/jwt/ec_p256_private.pem");

    fn jwk(id: &str) -> Value {
        let key = EncodingKey::from_ec_pem(EC_PRIVATE).expect("a private key");
        let mut jwk = Jwk::from_encoding_key(&key, Algorithm::ES256).expect("a key");
        jwk.common.key_id = Some(id.to_string());
        serde_json::to_value(jwk).expect("the key serializes")
    }

    fn with(mut jwk: Value, name: &str, value: Value) -> Value {
        jwk[name] = value;
        jwk
    }

    fn without(mut jwk: Value, name: &str) -> Value {
        jwk.as_object_mut().expect("an object").remove(name);
        jwk
    }

    fn ids(keys: &Value, algorithm: Algorithm) -> Vec<String> {
        let body = serde_json::to_vec(&json!({ "keys": keys })).expect("the set serializes");
        let mut ids: Vec<_> = parse_keys(&body, algorithm).expect("a key set").into_keys().collect();
        ids.sort();
        ids
    }

    #[test]
    fn keys_that_cannot_verify_the_algorithm_are_ignored() {
        let keys = json!([
            jwk("full"),
            without(jwk("no-alg"), "alg"),
            with(jwk("sig"), "use", json!("sig")),
            with(jwk("verify"), "key_ops", json!(["verify"])),
            with(jwk("other-alg"), "alg", json!("ES384")),
            with(jwk("enc"), "use", json!("enc")),
            with(jwk("sign-only"), "key_ops", json!(["sign"])),
            with(jwk("off-curve"), "x", json!("AAAA")),
            with(jwk("other-curve"), "crv", json!("secp256k1")),
            without(jwk("no-id"), "kid"),
            { "kty": "oct", "kid": "secret", "k": "c2VjcmV0LXNlY3JldC1zZWNyZXQtc2VjcmV0LXNlY3JldA" },
            { "kty": "future", "kid": "future" },
            "not a key",
        ]);

        assert_eq!(ids(&keys, Algorithm::ES256), ["full", "no-alg", "sig", "verify"]);
        assert!(ids(&keys, Algorithm::RS256).is_empty());
    }

    #[test]
    fn an_ed25519_key_of_the_wrong_length_is_ignored() {
        let keys = json!([{ "kty": "OKP", "crv": "Ed25519", "kid": "short", "x": "AAAA" }]);

        assert!(ids(&keys, Algorithm::EdDSA).is_empty());
    }

    #[test]
    fn a_document_without_keys_is_an_error() {
        for body in ["", "{}", "[]", r#"{"keys": {}}"#, "<html></html>"] {
            assert!(parse_keys(body.as_bytes(), Algorithm::ES256).is_err(), "{body}");
        }
    }

    #[test]
    fn a_plain_http_url_needs_a_loopback_address() {
        for (url, is_loopback) in [
            ("https://issuer.example.com/keys", false),
            ("https://localhost/keys", true),
            ("http://localhost:8080/keys", true),
            ("http://127.0.0.1:8080/keys", true),
            ("http://[::1]:8080/keys", true),
        ] {
            assert_eq!(parse_url(FIELD, url).expect(url).1, is_loopback, "{url}");
        }
        for url in [
            "http://issuer.example.com/keys",
            "http://localhost.example.com/keys",
            "http://10.0.0.1/keys",
            "ftp://localhost/keys",
            "file:///keys.json",
            "https://user:password@issuer.example.com/keys",
            "issuer.example.com/keys",
            "",
        ] {
            let error = parse_url(FIELD, url).expect_err(url);

            assert!(
                matches!(&error, ConfigError::InvalidValue { field, .. } if field == "server.jwt_auth.key.url"),
                "{error:?}"
            );
            assert!(!error.to_string().contains("password"), "{error}");
        }
    }

    #[test]
    fn a_duration_of_zero_is_an_invalid_value() {
        for (ttl, interval, expected) in [
            (Some(0), None, "server.jwt_auth.key.cache_ttl_ms"),
            (None, Some(0), "server.jwt_auth.key.min_refresh_interval_ms"),
        ] {
            let error = JwksCache::new(
                FIELD,
                Algorithm::ES256,
                "https://issuer.example.com/keys",
                ttl,
                interval,
            )
            .expect_err(expected);

            assert!(
                matches!(&error, ConfigError::InvalidValue { field, .. } if field == expected),
                "{error:?}"
            );
        }
    }

    #[test]
    fn an_hmac_algorithm_cannot_use_a_key_set() {
        let error = JwksCache::new(FIELD, Algorithm::HS256, "https://issuer.example.com/keys", None, None)
            .expect_err("no public key");

        assert!(matches!(error, ConfigError::UnusableJwtKey { .. }), "{error:?}");
    }
}
