//! Debug output and serialized configuration never contain a JWT secret or an API key.

use serde_json::{Value, json};
use spikard_http::{ApiKeyConfig, JwtConfig, Route, RouteMetadata, SecretString, ServerConfig};

const JWT_SECRET: &str = "jwt-secret-do-not-print";
const API_KEYS: [&str; 2] = ["first-key-do-not-print", "second-key-do-not-print"];
/// A secret that lost its quotes in the configuration file.
const NUMERIC_SECRET: u64 = 9_081_726_354;

fn server_config() -> ServerConfig {
    ServerConfig {
        jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET).with_issuer("visible-issuer")),
        api_key_auth: Some(ApiKeyConfig::from_keys(API_KEYS).with_header_name("X-Visible-Header")),
        ..Default::default()
    }
}

fn route_metadata() -> RouteMetadata {
    let ServerConfig {
        jwt_auth, api_key_auth, ..
    } = server_config();
    RouteMetadata {
        path: "/protected".to_string(),
        handler_name: "protected".to_string(),
        jwt_auth,
        api_key_auth,
        ..Default::default()
    }
}

/// Check that `text` describes the authentication settings but holds no secret.
fn assert_redacted(text: &str) {
    for visible in ["visible-issuer", "X-Visible-Header"] {
        assert!(text.contains(visible), "{visible} is missing from {text}");
    }
    for secret in std::iter::once(JWT_SECRET).chain(API_KEYS) {
        assert!(!text.contains(secret), "{secret} is present in {text}");
    }
}

#[test]
fn debug_output_of_a_server_config_contains_no_secret() {
    assert_redacted(&format!("{:?}", server_config()));
    assert_redacted(&format!("{:#?}", server_config()));
}

#[test]
fn debug_output_of_route_metadata_contains_no_secret() {
    assert_redacted(&format!("{:?}", route_metadata()));
}

#[test]
fn debug_output_of_a_route_contains_no_secret() {
    let RouteMetadata {
        jwt_auth, api_key_auth, ..
    } = route_metadata();
    let route = Route {
        jwt_auth,
        api_key_auth,
        ..Route::default()
    };

    assert_redacted(&format!("{route:?}"));
}

#[test]
fn serialized_configuration_omits_the_secret_fields() {
    let server = serde_json::to_value(server_config()).expect("server config serializes");
    let route = serde_json::to_value(route_metadata()).expect("route metadata serializes");
    for value in [server, route] {
        assert_redacted(&value.to_string());
        assert_eq!(value["jwt_auth"].get("key"), None);
        assert_eq!(value["api_key_auth"].get("keys"), None);
    }
}

/// The form in which the bindings hand their configuration to the core.
#[test]
fn a_server_config_is_built_from_plain_json_strings() {
    let mut value = serde_json::to_value(ServerConfig::default()).expect("default config serializes");
    value["jwt_auth"] = json!({ "key": { "type": "secret", "secret": JWT_SECRET } });
    value["api_key_auth"] = json!({ "keys": API_KEYS });

    let config: ServerConfig = serde_json::from_value(value).expect("config parses");
    let key = serde_json::to_value(config.jwt_auth.expect("jwt_auth is set").key).expect("key serializes");
    assert_eq!(key, json!({ "type": "secret", "secret": JWT_SECRET }));
    let keys = config.api_key_auth.expect("api_key_auth is set").keys;
    let keys: Vec<&str> = keys.iter().map(SecretString::expose_secret).collect();
    assert_eq!(keys, API_KEYS);
}

/// Parse errors reach the logs, so they must not quote a value that stands in the place of a secret.
#[test]
fn a_rejected_setting_does_not_quote_the_secret() {
    for (value, reason) in [
        (
            json!({ "jwt_auth": { "secret": JWT_SECRET } }),
            "unknown field `secret`",
        ),
        (
            json!({ "jwt_auth": { "key": { "type": "secret", "secret": JWT_SECRET }, "enabled": true } }),
            "unknown field `enabled`",
        ),
        (
            json!({ "api_key_auth": { "keys": API_KEYS, "header": "X-API-Key" } }),
            "unknown field `header`",
        ),
        (
            json!({ "jwt_auth": { "key": JWT_SECRET } }),
            "expected an object with a `type`",
        ),
        (
            json!({ "jwt_auth": { "key": { "type": "secret", "secret": NUMERIC_SECRET } } }),
            "invalid secret, expected a string",
        ),
        (
            json!({ "api_key_auth": { "keys": API_KEYS[0] } }),
            "expected a list of strings",
        ),
        (
            json!({ "api_key_auth": { "keys": [NUMERIC_SECRET] } }),
            "invalid secret, expected a string",
        ),
    ] {
        let mut config: Value = serde_json::to_value(ServerConfig::default()).expect("default config serializes");
        for (name, setting) in value.as_object().expect("an object") {
            config[name] = setting.clone();
        }
        let from_text = serde_json::from_str::<ServerConfig>(&config.to_string());
        let from_value = serde_json::from_value::<ServerConfig>(config);
        for result in [from_text, from_value] {
            let error = result.expect_err("the setting is rejected").to_string();
            assert!(error.contains(reason), "{error}");
            assert!(!error.contains("do-not-print"), "{error}");
            assert!(!error.contains(&NUMERIC_SECRET.to_string()), "{error}");
        }
    }
}
