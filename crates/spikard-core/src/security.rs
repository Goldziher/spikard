//! Authentication settings, used unchanged for a whole server and for one route.

use crate::secret::{REDACTED, SecretString};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};
use std::fmt;

/// Leaves a field out of every serialized value.
// ~keep Not `skip_serializing`: alef 1.0.3 then exposes a `deny_unknown_fields` type, and each type that holds one, to Swift as an opaque handle instead of a struct.
const fn omit_secret<T>(_: &T) -> bool {
    true
}

/// Stands in for the `Serialize` that [`SecretString`] does not have. [`omit_secret`] keeps serde from calling it.
fn serialize_nothing<T: ?Sized, S: Serializer>(_: &T, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_none()
}

/// JWT bearer authentication. A server or a route that has this value requires a valid token.
///
/// Serialization omits `key`, so a serialized value is not a complete configuration.
///
/// ```
/// use spikard_core::JwtConfig;
///
/// let config = JwtConfig::from_secret("a-32-byte-secret-from-the-environment")
///     .with_audience(["https://api.example.com"])
///     .with_issuer("https://auth.example.com");
/// assert!(!format!("{config:?}").contains("a-32-byte-secret-from-the-environment"));
/// ```
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JwtConfig {
    /// Signature algorithm a token must use
    pub algorithm: JwtAlgorithm,
    /// Key that verifies the signature. Without one the server does not start
    #[serde(skip_serializing_if = "omit_secret")]
    pub key: Option<JwtKeySource>,
    /// Accepted audiences. A token must name one of them; empty means the audience is not checked
    pub audience: Vec<String>,
    /// Issuer a token must name. Without one the issuer is not checked
    pub issuer: Option<String>,
    /// Clock difference in seconds to tolerate for the expiry and not-before times
    pub leeway_secs: u64,
}

impl JwtConfig {
    /// Verify HS256 signatures with a shared secret of at least 32 bytes.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn from_secret(secret: impl Into<SecretString>) -> Self {
        Self {
            key: Some(JwtKeySource::Secret { secret: secret.into() }),
            ..Self::default()
        }
    }

    /// Verify signatures with a public key in PEM format.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn from_public_key_pem(algorithm: JwtAlgorithm, pem: impl Into<String>) -> Self {
        Self {
            algorithm,
            key: Some(JwtKeySource::PublicKeyPem { pem: pem.into() }),
            ..Self::default()
        }
    }

    /// Verify signatures with the public keys of a JSON Web Key Set.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn from_jwks_url(algorithm: JwtAlgorithm, url: impl Into<String>) -> Self {
        Self {
            algorithm,
            key: Some(JwtKeySource::Jwks {
                url: url.into(),
                cache_ttl_ms: None,
                min_refresh_interval_ms: None,
            }),
            ..Self::default()
        }
    }

    /// Set the signature algorithm.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn with_algorithm(mut self, algorithm: JwtAlgorithm) -> Self {
        self.algorithm = algorithm;
        self
    }

    /// Set the accepted audiences.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn with_audience(mut self, audience: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.audience = audience.into_iter().map(Into::into).collect();
        self
    }

    /// Set the required issuer.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn with_issuer(mut self, issuer: impl Into<String>) -> Self {
        self.issuer = Some(issuer.into());
        self
    }

    /// Set the tolerated clock difference in seconds.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn with_leeway_secs(mut self, leeway_secs: u64) -> Self {
        self.leeway_secs = leeway_secs;
        self
    }
}

/// Signature algorithm of a JWT, serialized under its JWA name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JwtAlgorithm {
    /// HMAC with SHA-256
    #[default]
    #[serde(rename = "HS256")]
    Hs256,
    /// HMAC with SHA-384
    #[serde(rename = "HS384")]
    Hs384,
    /// HMAC with SHA-512
    #[serde(rename = "HS512")]
    Hs512,
    /// RSA PKCS#1 v1.5 with SHA-256
    #[serde(rename = "RS256")]
    Rs256,
    /// RSA PKCS#1 v1.5 with SHA-384
    #[serde(rename = "RS384")]
    Rs384,
    /// RSA PKCS#1 v1.5 with SHA-512
    #[serde(rename = "RS512")]
    Rs512,
    /// RSA PSS with SHA-256
    #[serde(rename = "PS256")]
    Ps256,
    /// RSA PSS with SHA-384
    #[serde(rename = "PS384")]
    Ps384,
    /// RSA PSS with SHA-512
    #[serde(rename = "PS512")]
    Ps512,
    /// ECDSA on P-256 with SHA-256
    #[serde(rename = "ES256")]
    Es256,
    /// ECDSA on P-384 with SHA-384
    #[serde(rename = "ES384")]
    Es384,
    /// Edwards-curve signatures
    #[serde(rename = "EdDSA")]
    EdDsa,
}

impl JwtAlgorithm {
    /// Name of the algorithm in the JWA registry, for example `RS256`.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hs256 => "HS256",
            Self::Hs384 => "HS384",
            Self::Hs512 => "HS512",
            Self::Rs256 => "RS256",
            Self::Rs384 => "RS384",
            Self::Rs512 => "RS512",
            Self::Ps256 => "PS256",
            Self::Ps384 => "PS384",
            Self::Ps512 => "PS512",
            Self::Es256 => "ES256",
            Self::Es384 => "ES384",
            Self::EdDsa => "EdDSA",
        }
    }

    /// Whether signing and verification use the same secret.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn is_symmetric(self) -> bool {
        matches!(self, Self::Hs256 | Self::Hs384 | Self::Hs512)
    }
}

/// Where the server gets the key that verifies the signature of a JWT.
///
/// Each algorithm needs a matching source. The server does not start when the source cannot verify the
/// configured algorithm.
///
/// `Debug` redacts the secret and serialization omits it, so a serialized [`JwtKeySource::Secret`]
/// cannot be read back. [`JwtKeySource::expose_json`] returns the complete value.
#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum JwtKeySource {
    /// A secret that the issuer and the server share, for HS256, HS384 and HS512
    Secret {
        /// The secret, at least 32 bytes
        #[serde(skip_serializing_if = "omit_secret", serialize_with = "serialize_nothing")]
        #[cfg_attr(alef, alef(sensitive))]
        secret: SecretString,
    },
    /// The public key of the issuer in PEM format, for the RS, PS and ES algorithms and `EdDSA`
    PublicKeyPem {
        /// The text of the key, with the `BEGIN PUBLIC KEY` and `END PUBLIC KEY` lines
        pem: String,
    },
    /// The address of a JSON Web Key Set, for the RS, PS and ES algorithms and `EdDSA`. The `kid` of a token names its key
    Jwks {
        /// The `https` address of the key set. A loopback address may use `http`
        url: String,
        /// How long the fetched keys are used before the server fetches the set again, in milliseconds. Default: 600000
        #[serde(default)]
        cache_ttl_ms: Option<u64>,
        /// Shortest time between two fetches, in milliseconds. It also limits fetches for an unknown `kid`. Default: 30000
        #[serde(default)]
        min_refresh_interval_ms: Option<u64>,
    },
}

impl JwtKeySource {
    /// The JSON form that deserializes into this value, **with the shared secret in plain text**.
    ///
    /// Serialization omits the secret. The language bindings use this to hand a key to the core.
    /// Do not log or store the result.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn expose_json(&self) -> Value {
        match self {
            Self::Secret { secret } => json!({ "type": "secret", "secret": secret.expose_secret() }),
            Self::PublicKeyPem { pem } => json!({ "type": "public_key_pem", "pem": pem }),
            Self::Jwks {
                url,
                cache_ttl_ms,
                min_refresh_interval_ms,
            } => json!({
                "type": "jwks",
                "url": url,
                "cache_ttl_ms": cache_ttl_ms,
                "min_refresh_interval_ms": min_refresh_interval_ms,
            }),
        }
    }
}

impl<'de> Deserialize<'de> for JwtKeySource {
    // ~keep Hand-written so that the error for another type does not quote the value. The derived impl quotes a plain string, and `"key": "the-secret"` is an easy mistake to make.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(
            remote = "JwtKeySource",
            tag = "type",
            rename_all = "snake_case",
            deny_unknown_fields
        )]
        enum Fields {
            Secret {
                // ~keep `deserialize_with` makes serde report a missing field as missing, not as a value of another type.
                #[serde(deserialize_with = "SecretString::deserialize")]
                secret: SecretString,
            },
            PublicKeyPem {
                pem: String,
            },
            Jwks {
                url: String,
                cache_ttl_ms: Option<u64>,
                min_refresh_interval_ms: Option<u64>,
            },
        }

        let value = Value::deserialize(deserializer)?;
        if !value.is_object() {
            return Err(D::Error::custom("invalid JWT key, expected an object with a `type`"));
        }
        Fields::deserialize(value).map_err(D::Error::custom)
    }
}

impl fmt::Debug for JwtKeySource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Secret { .. } => f
                .debug_struct("Secret")
                .field("secret", &format_args!("{REDACTED}"))
                .finish(),
            Self::PublicKeyPem { pem } => f.debug_struct("PublicKeyPem").field("pem", pem).finish(),
            Self::Jwks {
                url,
                cache_ttl_ms,
                min_refresh_interval_ms,
            } => f
                .debug_struct("Jwks")
                .field("url", url)
                .field("cache_ttl_ms", cache_ttl_ms)
                .field("min_refresh_interval_ms", min_refresh_interval_ms)
                .finish(),
        }
    }
}

/// API key authentication. A server or a route that has this value requires one of the keys.
///
/// Serialization omits `keys`, so a serialized value is not a complete configuration.
// ~keep The `serde` attributes describe the hand-written `Deserialize` to alef, which reads them from the source.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ApiKeyConfig {
    /// Accepted keys. With an empty list the server does not start
    #[serde(skip_serializing_if = "omit_secret", serialize_with = "serialize_nothing")]
    #[cfg_attr(alef, alef(sensitive))]
    pub keys: Vec<SecretString>,
    /// Header that carries the key, `X-API-Key` when unset
    pub header_name: Option<String>,
    /// Query parameter that can also carry the key, for a client that cannot send a header.
    /// The header wins when a request has both. Unset means the query is never read.
    ///
    /// A key in a URL is written to access logs, proxy logs, browser history and traces. The spans of this
    /// server show the path only. Set this only when every place that records the URL can be trusted with
    /// the key
    pub query_parameter: Option<String>,
}

impl<'de> Deserialize<'de> for ApiKeyConfig {
    // ~keep Hand-written because alef 1.0.3 does not accept `deserialize_with` on a field of a `deny_unknown_fields` type.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Default, Deserialize)]
        #[serde(rename = "ApiKeyConfig", default, deny_unknown_fields)]
        struct Fields {
            #[serde(deserialize_with = "deserialize_keys")]
            keys: Vec<SecretString>,
            header_name: Option<String>,
            query_parameter: Option<String>,
        }

        let Fields {
            keys,
            header_name,
            query_parameter,
        } = Fields::deserialize(deserializer)?;
        Ok(Self {
            keys,
            header_name,
            query_parameter,
        })
    }
}

/// Read the accepted keys. The error for another type does not quote the value.
fn deserialize_keys<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<SecretString>, D::Error> {
    match Value::deserialize(deserializer)? {
        keys @ Value::Array(_) => Vec::deserialize(keys).map_err(D::Error::custom),
        _ => Err(D::Error::custom("invalid API keys, expected a list of strings")),
    }
}

impl ApiKeyConfig {
    /// Header that carries the key when a configuration names none.
    #[cfg_attr(alef, alef(skip))]
    pub const DEFAULT_HEADER_NAME: &'static str = "X-API-Key";

    /// Accept these keys.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn from_keys(keys: impl IntoIterator<Item = impl Into<SecretString>>) -> Self {
        Self {
            keys: keys.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    /// Set the header that carries the key.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn with_header_name(mut self, header_name: impl Into<String>) -> Self {
        self.header_name = Some(header_name.into());
        self
    }

    /// Also accept the key from this query parameter. See [`ApiKeyConfig::query_parameter`] for the risk.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn with_query_parameter(mut self, query_parameter: impl Into<String>) -> Self {
        self.query_parameter = Some(query_parameter.into());
        self
    }

    /// Header that carries the key.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn effective_header_name(&self) -> &str {
        self.header_name.as_deref().unwrap_or(Self::DEFAULT_HEADER_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKER: &str = "do-not-print";

    #[test]
    fn debug_output_contains_no_secret() {
        let jwt = format!("{:?}", JwtConfig::from_secret(MARKER));
        assert!(jwt.contains("[redacted]") && !jwt.contains(MARKER), "{jwt}");

        let keys = format!("{:?}", ApiKeyConfig::from_keys([MARKER]));
        assert!(keys.contains("[redacted]") && !keys.contains(MARKER), "{keys}");
    }

    #[test]
    fn serialization_omits_secret_fields() {
        let jwt = JwtConfig::from_secret(MARKER).with_issuer("issuer");
        assert_eq!(
            serde_json::to_value(jwt).unwrap(),
            json!({ "algorithm": "HS256", "audience": [], "issuer": "issuer", "leeway_secs": 0 })
        );
        assert_eq!(
            serde_json::to_value(ApiKeyConfig::from_keys([MARKER])).unwrap(),
            json!({ "header_name": null, "query_parameter": null })
        );
    }

    #[test]
    fn serialization_omits_the_shared_secret_of_a_key_source() {
        let source = JwtKeySource::Secret { secret: MARKER.into() };
        assert_eq!(serde_json::to_value(source).unwrap(), json!({ "type": "secret" }));
    }

    #[test]
    fn the_exposed_json_of_a_key_source_deserializes_into_the_same_key() {
        let sources = [
            JwtKeySource::Secret { secret: MARKER.into() },
            JwtKeySource::PublicKeyPem { pem: "PEM".to_owned() },
            JwtKeySource::Jwks {
                url: "https://issuer.example/keys".to_owned(),
                cache_ttl_ms: Some(1),
                min_refresh_interval_ms: None,
            },
        ];
        for source in sources {
            let exposed = source.expose_json();
            let read: JwtKeySource = serde_json::from_value(exposed.clone()).unwrap();
            assert_eq!(read.expose_json(), exposed);
        }
        let secret = JwtKeySource::Secret { secret: MARKER.into() };
        assert_eq!(secret.expose_json(), json!({ "type": "secret", "secret": MARKER }));
    }

    #[test]
    fn jwt_config_deserializes_with_defaults() {
        let config: JwtConfig =
            serde_json::from_value(json!({ "key": { "type": "secret", "secret": "s3cr3t" } })).unwrap();
        assert_eq!(config.algorithm, JwtAlgorithm::Hs256);
        assert!(matches!(config.key, Some(JwtKeySource::Secret { secret }) if secret.expose_secret() == "s3cr3t"));
        assert!(config.audience.is_empty());
        assert!(config.issuer.is_none());
        assert_eq!(config.leeway_secs, 0);
    }

    #[test]
    fn every_key_source_deserializes() {
        let parse = |value| serde_json::from_value::<JwtKeySource>(value).unwrap();
        assert!(matches!(
            parse(json!({ "type": "public_key_pem", "pem": "PEM" })),
            JwtKeySource::PublicKeyPem { pem } if pem == "PEM"
        ));
        assert!(matches!(
            parse(json!({ "type": "jwks", "url": "https://issuer.example/keys" })),
            JwtKeySource::Jwks { url, cache_ttl_ms: None, min_refresh_interval_ms: None }
                if url == "https://issuer.example/keys"
        ));
    }

    #[test]
    fn a_key_source_must_be_complete() {
        for (value, missing) in [
            (json!({ "secret": MARKER }), "type"),
            (json!({ "type": "secret" }), "secret"),
            (json!({ "type": "jwks" }), "url"),
        ] {
            let error = serde_json::from_value::<JwtKeySource>(value).unwrap_err().to_string();
            assert_eq!(error, format!("missing field `{missing}`"));
        }
        assert!(serde_json::from_value::<JwtKeySource>(json!({ "type": "certificate" })).is_err());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        for removed in ["enabled", "secret", "public_key", "leeway"] {
            let error = serde_json::from_value::<JwtConfig>(json!({ removed: "x" })).unwrap_err();
            assert!(error.to_string().contains(removed), "{error}");
        }
        for unknown in ["enabled", "header"] {
            let error = serde_json::from_value::<ApiKeyConfig>(json!({ unknown: "x" })).unwrap_err();
            assert!(error.to_string().contains(unknown), "{error}");
        }
    }

    #[test]
    fn an_unknown_algorithm_is_rejected() {
        assert!(serde_json::from_value::<JwtConfig>(json!({ "algorithm": "none" })).is_err());
    }

    #[test]
    fn as_str_matches_the_serialized_name() {
        for (algorithm, symmetric) in [
            (JwtAlgorithm::Hs256, true),
            (JwtAlgorithm::Hs384, true),
            (JwtAlgorithm::Hs512, true),
            (JwtAlgorithm::Rs256, false),
            (JwtAlgorithm::Rs384, false),
            (JwtAlgorithm::Rs512, false),
            (JwtAlgorithm::Ps256, false),
            (JwtAlgorithm::Ps384, false),
            (JwtAlgorithm::Ps512, false),
            (JwtAlgorithm::Es256, false),
            (JwtAlgorithm::Es384, false),
            (JwtAlgorithm::EdDsa, false),
        ] {
            assert_eq!(serde_json::to_value(algorithm).unwrap(), algorithm.as_str());
            assert_eq!(algorithm.is_symmetric(), symmetric, "{algorithm:?}");
        }
    }

    #[test]
    fn api_key_config_deserializes_with_the_default_header() {
        let config: ApiKeyConfig = serde_json::from_value(json!({ "keys": ["k1", "k2"] })).unwrap();
        let keys: Vec<&str> = config.keys.iter().map(SecretString::expose_secret).collect();
        assert_eq!(keys, ["k1", "k2"]);
        assert_eq!(config.effective_header_name(), "X-API-Key");
        assert_eq!(config.query_parameter, None);
        assert_eq!(config.with_header_name("X-Key").effective_header_name(), "X-Key");

        let config: ApiKeyConfig = serde_json::from_value(json!({ "query_parameter": "token" })).unwrap();
        assert_eq!(config.query_parameter.as_deref(), Some("token"));
    }
}
