//! Builds the representation of every document in `testing_data/openapi_schemas`.
//!
//! The snapshots are in `tests/fixtures/ir/openapi`. After an intended change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test openapi_ir_snapshots` and review
//! the diff.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use spikard_codegen::frontend::{Parsed, openapi};
use spikard_codegen::ir::{Api, HttpMethod, OperationBinding, ParameterLocation, ResponseCondition, Shape};

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";
const REFERENCE: &str = "reference_3_1.yaml";
const METHODS: [&str; 8] = ["get", "put", "post", "delete", "options", "head", "patch", "trace"];

fn spec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas")
}

fn snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir/openapi")
}

fn file_names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .into_string()
                .expect("UTF-8 name")
        })
        .collect()
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn parse(name: &str) -> Parsed {
    openapi::parse(&read(&spec_dir().join(name))).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The document as plain JSON, read without the front end.
fn raw(name: &str) -> Value {
    let text = read(&spec_dir().join(name));
    serde_json::from_str(&text)
        .or_else(|_| serde_saphyr::from_str(&text))
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn render(parsed: &Parsed) -> String {
    let mut text = serde_json::to_string_pretty(parsed).expect("the representation serialises");
    text.push('\n');
    text
}

#[test]
fn every_spec_matches_its_snapshot() {
    let specs = file_names(&spec_dir());
    assert!(
        specs.contains(REFERENCE),
        "the reference spec is missing from {specs:?}"
    );
    let mut stale = Vec::new();
    for name in &specs {
        let actual = render(&parse(name));
        let path = snapshot_dir().join(format!("{name}.ir.json"));
        if std::env::var_os(UPDATE_VARIABLE).is_some() {
            fs::write(&path, &actual).expect("write snapshot");
        } else if !path.exists() {
            stale.push(format!("{name}: no snapshot"));
        } else if let Some((number, (expected, found))) = read(&path)
            .lines()
            .zip(actual.lines())
            .enumerate()
            .find(|(_, (expected, found))| expected != found)
        {
            stale.push(format!("{name}:{}: expected `{expected}`, found `{found}`", number + 1));
        } else if read(&path) != actual {
            stale.push(format!("{name}: one is a prefix of the other"));
        }
    }
    assert!(stale.is_empty(), "stale snapshots:\n{}", stale.join("\n"));
}

#[test]
fn every_snapshot_has_a_spec() {
    let expected: BTreeSet<_> = file_names(&spec_dir())
        .into_iter()
        .map(|name| format!("{name}.ir.json"))
        .collect();
    assert_eq!(file_names(&snapshot_dir()), expected);
}

/// Everything `spec` declares that `api` lacks: operations, parameters, responses, schemas and
/// their properties.
fn missing_from_ir(spec: &Value, api: &Api) -> Vec<String> {
    let mut missing = Vec::new();
    for (path, item) in entries(&spec["paths"]) {
        let item = resolve(spec, item);
        for (key, operation) in entries(item).filter(|(key, _)| METHODS.contains(&key.as_str())) {
            let label = format!("{key} {path}");
            let binding = OperationBinding::Http {
                method: HttpMethod::from_key(key).expect("a known method"),
                path: path.clone(),
            };
            let Some(found) = api.operations.iter().find(|candidate| candidate.binding == binding) else {
                missing.push(format!("operation {label}"));
                continue;
            };
            for parameter in items(&item["parameters"]).chain(items(&operation["parameters"])) {
                let parameter = resolve(spec, parameter);
                let (name, location) = (text(&parameter["name"]), text(&parameter["in"]));
                let present = found
                    .parameters
                    .iter()
                    .any(|candidate| candidate.name == name && location_key(candidate.location) == location);
                if !present {
                    missing.push(format!("parameter {label} {location} {name}"));
                }
            }
            for (status, _) in entries(&operation["responses"]) {
                if !found
                    .responses
                    .iter()
                    .any(|candidate| condition_key(&candidate.condition) == *status)
                {
                    missing.push(format!("response {label} {status}"));
                }
            }
        }
    }
    for (name, schema) in entries(&spec["components"]["schemas"]) {
        let Some(definition) = api.types.get(name) else {
            missing.push(format!("schema {name}"));
            continue;
        };
        for (property, _) in entries(&schema["properties"]) {
            let present = matches!(
                &definition.shape,
                Shape::Struct { fields, .. } if fields.iter().any(|field| field.name == *property)
            );
            if !present {
                missing.push(format!("property {name}.{property}"));
            }
        }
    }
    missing
}

fn entries(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a string")
}

fn resolve<'a>(spec: &'a Value, value: &'a Value) -> &'a Value {
    value.get("$ref").map_or(value, |reference| {
        let pointer = text(reference).strip_prefix('#').expect("a local reference");
        resolve(spec, spec.pointer(pointer).expect("a resolvable reference"))
    })
}

const fn location_key(location: ParameterLocation) -> &'static str {
    match location {
        ParameterLocation::Path => "path",
        ParameterLocation::Query => "query",
        ParameterLocation::Header => "header",
        ParameterLocation::Cookie => "cookie",
        ParameterLocation::RpcParams => "params",
    }
}

fn condition_key(condition: &ResponseCondition) -> String {
    match condition {
        ResponseCondition::Status { code } => code.to_string(),
        ResponseCondition::StatusClass { class } => format!("{class}XX"),
        ResponseCondition::Default => "default".to_owned(),
        ResponseCondition::RpcResult { name } => name.clone(),
        ResponseCondition::RpcError { code, .. } => code.to_string(),
    }
}

#[test]
fn every_operation_parameter_and_schema_is_in_the_ir() {
    for name in file_names(&spec_dir()) {
        let spec = raw(&name);
        assert!(entries(&spec["paths"]).count() > 0, "{name} declares no paths");
        assert_eq!(
            missing_from_ir(&spec, &parse(&name).api),
            Vec::<String>::new(),
            "{name}"
        );
    }
}

/// The check above must notice a front end that drops something, so drop one thing of each kind.
#[test]
fn a_dropped_construct_is_reported() {
    let spec = raw(REFERENCE);
    let api = parse(REFERENCE).api;

    let mut without_operation = api.clone();
    without_operation
        .operations
        .retain(|operation| operation.id != "createShipment");
    assert_eq!(
        missing_from_ir(&spec, &without_operation),
        ["operation post /shipments"]
    );

    let mut without_parameter = api.clone();
    for operation in &mut without_parameter.operations {
        operation.parameters.retain(|parameter| parameter.name != "page-size");
    }
    assert_eq!(
        missing_from_ir(&spec, &without_parameter),
        ["parameter get /shipments query page-size"]
    );

    let mut without_response = api.clone();
    for operation in &mut without_response.operations {
        operation
            .responses
            .retain(|response| response.condition != ResponseCondition::Default);
    }
    assert_eq!(
        missing_from_ir(&spec, &without_response),
        ["response get /shipments default"]
    );

    let mut without_schema = api.clone();
    without_schema.types.shift_remove("Resource");
    assert_eq!(missing_from_ir(&spec, &without_schema), ["schema Resource"]);

    let mut without_field = api;
    if let Some(definition) = without_field.types.get_mut("Address")
        && let Shape::Struct { fields, .. } = &mut definition.shape
    {
        fields.retain(|field| field.name != "city");
    }
    assert_eq!(missing_from_ir(&spec, &without_field), ["property Address.city"]);
}
