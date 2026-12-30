//! Every type of the server configuration rejects a key that it does not have.
//!
//! The list of types is checked against the sources, so a new type cannot be left out of it.

#![cfg(not(target_arch = "wasm32"))]

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use spikard_http::{
    ApiKeyConfig, AsyncApiConfig, BackgroundTaskConfig, CompressionConfig, ContactInfo, CorsConfig, HealthConfig,
    HstsConfig, JsonRpcConfig, JwtConfig, JwtKeySource, LicenseInfo, MultipartConfig, OpenApiConfig, RateLimitConfig,
    SecurityHeadersConfig, SecuritySchemeInfo, ServerConfig, ServerInfo, SseConfig, StaticFilesConfig, WebSocketConfig,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

type Parse = fn(Value) -> Result<(), String>;

fn parse<T: DeserializeOwned>(value: Value) -> Result<(), String> {
    serde_json::from_value::<T>(value)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Each configuration type, with one object for each of its forms. Only the tag of a tagged form is needed: the
/// unknown key is reported before a missing one.
fn configuration_types() -> Vec<(&'static str, Parse, Vec<Value>)> {
    let plain = || vec![json!({})];
    vec![
        ("ApiKeyConfig", parse::<ApiKeyConfig> as Parse, plain()),
        ("AsyncApiConfig", parse::<AsyncApiConfig>, plain()),
        ("BackgroundTaskConfig", parse::<BackgroundTaskConfig>, plain()),
        ("CompressionConfig", parse::<CompressionConfig>, plain()),
        ("ContactInfo", parse::<ContactInfo>, plain()),
        ("CorsConfig", parse::<CorsConfig>, plain()),
        ("HealthConfig", parse::<HealthConfig>, plain()),
        ("HstsConfig", parse::<HstsConfig>, plain()),
        ("JsonRpcConfig", parse::<JsonRpcConfig>, plain()),
        ("JwtConfig", parse::<JwtConfig>, plain()),
        (
            "JwtKeySource",
            parse::<JwtKeySource>,
            vec![
                json!({ "type": "secret" }),
                json!({ "type": "public_key_pem" }),
                json!({ "type": "jwks" }),
            ],
        ),
        ("LicenseInfo", parse::<LicenseInfo>, plain()),
        ("MultipartConfig", parse::<MultipartConfig>, plain()),
        ("OpenApiConfig", parse::<OpenApiConfig>, plain()),
        ("RateLimitConfig", parse::<RateLimitConfig>, plain()),
        ("SecurityHeadersConfig", parse::<SecurityHeadersConfig>, plain()),
        (
            "SecuritySchemeInfo",
            parse::<SecuritySchemeInfo>,
            vec![json!({ "type": "http" }), json!({ "type": "apiKey" })],
        ),
        ("ServerConfig", parse::<ServerConfig>, plain()),
        ("ServerInfo", parse::<ServerInfo>, plain()),
        ("SseConfig", parse::<SseConfig>, plain()),
        ("StaticFilesConfig", parse::<StaticFilesConfig>, plain()),
        ("WebSocketConfig", parse::<WebSocketConfig>, plain()),
    ]
}

#[test]
fn every_configuration_type_names_an_unknown_field() {
    for (name, parse, forms) in configuration_types() {
        for mut form in forms {
            form["surprise"] = json!(1);
            let error = parse(form.clone()).expect_err(name);
            let expected = format!("{name}: unknown field `surprise`");
            assert!(error.starts_with(&expected), "{name} {form}: {error}");
        }
    }
}

#[test]
fn a_nested_unknown_field_names_only_the_type_that_has_it() {
    let error = parse::<ServerConfig>(json!({ "compression": { "gzipp": true } })).expect_err("an unknown field");

    assert!(error.starts_with("CompressionConfig: unknown field `gzipp`"), "{error}");
}

#[test]
fn the_list_holds_every_type_that_the_configuration_contains() {
    let listed: BTreeSet<String> = configuration_types()
        .iter()
        .map(|(name, ..)| (*name).to_owned())
        .collect();

    assert_eq!(listed, contained_types(&["ServerConfig", "CorsConfig"]));
}

#[test]
fn the_documents_of_the_user_accept_any_key() {
    let spec = json!({ "asyncapi": "3.0.0", "x-surprise": { "surprise": 1 } });
    let config: ServerConfig =
        serde_json::from_value(json!({ "asyncapi": { "spec": spec, "enabled": true } })).expect("any document");

    assert_eq!(config.asyncapi.and_then(|asyncapi| asyncapi.spec), Some(spec));
}

/// A public struct or enum of the sources.
struct Item {
    is_enum: bool,
    /// The lines between the braces, without comments, attributes and skipped fields
    body: Vec<String>,
}

/// The structs, and the enums with data, that `roots` are made of, the roots included.
fn contained_types(roots: &[&str]) -> BTreeSet<String> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut items = BTreeMap::new();
    for directory in [manifest.join("src"), manifest.join("../spikard-core/src")] {
        read_items(&directory, &mut items);
    }

    let mut pending: Vec<String> = roots.iter().map(|root| (*root).to_owned()).collect();
    let mut seen = BTreeSet::new();
    let mut found = BTreeSet::new();
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let item = items.get(&name).unwrap_or_else(|| panic!("no source defines {name}"));
        // An enum without data has no fields to check.
        if !item.is_enum || item.body.iter().any(|line| line.contains(['{', '('])) {
            found.insert(name);
        }
        for line in &item.body {
            let types = if item.is_enum {
                line.as_str()
            } else {
                line.split_once(':').map_or("", |(_, types)| types)
            };
            pending.extend(
                types
                    .split(|character: char| !character.is_alphanumeric() && character != '_')
                    .filter(|word| items.contains_key(*word))
                    .map(str::to_owned),
            );
        }
    }
    found
}

fn read_items(directory: &Path, items: &mut BTreeMap<String, Item>) {
    let entries = std::fs::read_dir(directory).expect("a source directory");
    for path in entries.map(|entry| entry.expect("a source entry").path()) {
        if path.is_dir() {
            read_items(&path, items);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            read_file(&path, items);
        }
    }
}

fn read_file(path: &Path, items: &mut BTreeMap<String, Item>) {
    let source = std::fs::read_to_string(path).expect("a source file");
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let (is_enum, rest) = match (line.strip_prefix("pub struct "), line.strip_prefix("pub enum ")) {
            (Some(rest), _) => (false, rest),
            (_, Some(rest)) => (true, rest),
            _ => continue,
        };
        // Tuple and unit structs have no named fields.
        if !rest.ends_with('{') {
            continue;
        }
        let name = rest
            .chars()
            .take_while(|character| character.is_alphanumeric() || *character == '_')
            .collect();
        let mut body = Vec::new();
        let mut skipped = false;
        for line in lines.by_ref().take_while(|line| *line != "}").map(str::trim) {
            if line.starts_with('#') {
                skipped |= line == "#[serde(skip)]";
            } else if !line.starts_with("//") && !line.is_empty() {
                if !skipped {
                    body.push(line.to_owned());
                }
                skipped = false;
            }
        }
        items.insert(name, Item { is_enum, body });
    }
}
