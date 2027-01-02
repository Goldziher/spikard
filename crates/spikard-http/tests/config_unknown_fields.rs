//! Every type of the server configuration rejects a field that it does not know.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use spikard_core::JwtKeySource;
use spikard_http::{
    ApiKeyConfig, AsyncApiConfig, BackgroundTaskConfig, CompressionConfig, ContactInfo, CorsConfig, HealthConfig,
    HstsConfig, JsonRpcConfig, JwtConfig, LicenseInfo, McpConfig, MultipartConfig, OpenApiConfig, RateLimitConfig,
    SecurityHeadersConfig, SecuritySchemeInfo, ServerConfig, ServerInfo, SseConfig, StaticFilesConfig, WebSocketConfig,
};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const UNKNOWN: &str = "not_a_setting";

/// The message of the error that `T` gives for `valid` with one field more.
fn error_of<T: DeserializeOwned>(mut valid: Value) -> Option<String> {
    if let Err(error) = serde_json::from_value::<T>(valid.clone()) {
        panic!("{valid} is not valid without the unknown field: {error}");
    }
    valid[UNKNOWN] = json!(true);
    serde_json::from_value::<T>(valid).err().map(|error| error.to_string())
}

type Case = (&'static str, fn(Value) -> Option<String>, Value);

macro_rules! case {
    ($type:ident, $valid:tt) => {
        (
            stringify!($type),
            error_of::<$type> as fn(Value) -> Option<String>,
            json!($valid),
        )
    };
}

fn cases() -> Vec<Case> {
    vec![
        case!(ApiKeyConfig, {}),
        case!(AsyncApiConfig, { "enabled": true }),
        case!(BackgroundTaskConfig, {}),
        case!(CompressionConfig, {}),
        case!(ContactInfo, {}),
        case!(CorsConfig, { "allowed_origins": [], "allowed_methods": [] }),
        case!(HealthConfig, {}),
        case!(HstsConfig, {}),
        case!(JsonRpcConfig, {}),
        case!(JwtConfig, {}),
        case!(JwtKeySource, { "type": "secret", "secret": "s" }),
        case!(JwtKeySource, { "type": "public_key_pem", "pem": "PEM" }),
        case!(JwtKeySource, { "type": "jwks", "url": "https://issuer.example/keys" }),
        case!(LicenseInfo, { "name": "MIT" }),
        case!(McpConfig, {}),
        case!(MultipartConfig, {}),
        case!(OpenApiConfig, { "enabled": true, "title": "API", "version": "1" }),
        case!(RateLimitConfig, {}),
        case!(SecurityHeadersConfig, {}),
        case!(SecuritySchemeInfo, { "type": "http", "scheme": "bearer" }),
        case!(SecuritySchemeInfo, { "type": "apiKey", "in": "header", "name": "X-Token" }),
        case!(ServerConfig, {}),
        case!(ServerInfo, { "url": "https://api.example.com" }),
        case!(SseConfig, {}),
        case!(StaticFilesConfig, { "directory": "public", "route_prefix": "/static" }),
        case!(WebSocketConfig, {}),
    ]
}

/// The fields of each public struct and enum below `directory`, by the name of the type.
///
/// A field with `#[serde(skip)]` is left out, because no configuration can set it.
fn collect_types(directory: &Path, types: &mut HashMap<String, Vec<String>>) {
    for entry in std::fs::read_dir(directory).expect("the source directory is readable") {
        let path = entry.expect("the entry is readable").path();
        if path.is_dir() {
            collect_types(&path, types);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let source = std::fs::read_to_string(&path).expect("the source is readable");
            let mut lines = source.lines();
            while let Some(line) = lines.next() {
                let Some(name) = line
                    .strip_prefix("pub struct ")
                    .or_else(|| line.strip_prefix("pub enum "))
                    .and_then(|rest| rest.strip_suffix(" {"))
                else {
                    continue;
                };
                let mut skipped = false;
                let body = types.entry(name.to_owned()).or_default();
                for line in lines.by_ref().take_while(|line| *line != "}").map(str::trim) {
                    if line == "#[serde(skip)]" {
                        skipped = true;
                    } else if !line.starts_with("#[") && !line.starts_with("//") && !std::mem::take(&mut skipped) {
                        body.push(line.to_owned());
                    }
                }
            }
        }
    }
}

/// The types that a server, a CORS or an MCP configuration can hold, without the enums whose variants have no fields.
///
/// `ServerConfig::mcp` is set in code only, so the MCP configuration is a root of its own.
fn configuration_types() -> BTreeSet<String> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut types = HashMap::new();
    collect_types(&manifest.join("src"), &mut types);
    collect_types(&manifest.join("../spikard-core/src"), &mut types);

    let mut found = BTreeSet::new();
    let mut pending = ["ServerConfig", "CorsConfig", "McpConfig"].map(str::to_owned).to_vec();
    while let Some(name) = pending.pop() {
        let body = &types[&name];
        let has_fields = body.iter().any(|line| line.contains(':') || line.contains('{'));
        if !has_fields || !found.insert(name.clone()) {
            continue;
        }
        pending.extend(
            body.iter()
                .filter_map(|line| line.split_once(':'))
                .flat_map(|(_, kind)| kind.split(|c: char| !c.is_alphanumeric() && c != '_'))
                .filter(|word| types.contains_key(*word))
                .map(str::to_owned),
        );
    }
    found
}

#[test]
fn every_configuration_type_has_a_case() {
    let listed: BTreeSet<String> = cases().iter().map(|(name, ..)| (*name).to_owned()).collect();
    assert_eq!(listed, configuration_types());
}

#[test]
fn an_unknown_field_is_an_error_that_names_it() {
    for (name, error_of, valid) in cases() {
        let error = error_of(valid).unwrap_or_else(|| panic!("{name} accepts an unknown field"));
        assert!(error.contains(&format!("unknown field `{UNKNOWN}`")), "{name}: {error}");
    }
}

#[test]
fn a_nested_unknown_field_is_rejected() {
    for config in [
        json!({ "compression": { UNKNOWN: true } }),
        json!({ "openapi": { "enabled": true, "title": "API", "version": "1", "contact": { UNKNOWN: true } } }),
        json!({ "security_headers": { "hsts": { UNKNOWN: true } } }),
    ] {
        let error = serde_json::from_value::<ServerConfig>(config).expect_err("the field is rejected");
        assert!(error.to_string().contains(UNKNOWN), "{error}");
    }
}

#[test]
fn a_document_of_the_user_accepts_any_key() {
    let spec = json!({ UNKNOWN: { UNKNOWN: null } });
    let config: ServerConfig = serde_json::from_value(json!({ "asyncapi": { "enabled": true, "spec": spec } }))
        .expect("the document is accepted");
    assert_eq!(config.asyncapi.and_then(|asyncapi| asyncapi.spec), Some(spec));
}

#[test]
fn a_serialized_configuration_is_accepted() {
    for config in [ServerConfig::default(), ServerConfig::development()] {
        let value = serde_json::to_value(config).expect("the configuration serializes");
        serde_json::from_value::<ServerConfig>(value).expect("the serialized configuration is accepted");
    }
}
