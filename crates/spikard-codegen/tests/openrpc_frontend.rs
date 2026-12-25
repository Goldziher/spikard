//! The representation of `OpenRPC` documents.
//!
//! The snapshots of `testing_data/openrpc_schemas` are in `tests/fixtures/ir/openrpc`. After an
//! intended change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test openrpc_frontend` and review the
//! diff.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use spikard_codegen::CodegenError;
use spikard_codegen::backend::Backend;
use spikard_codegen::frontend::{DiagnosticKind, Parsed, openrpc};
use spikard_codegen::ir::{
    Api, Operation, OperationBinding, ParameterLocation, ParamsStructure, ResponseCondition, Schema, Shape, SpecFormat,
    Type,
};

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";
const USER_SERVICE: &str = "user_service.json";

fn spec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openrpc_schemas")
}

fn snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir/openrpc")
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

fn parse_file(name: &str) -> Parsed {
    openrpc::parse(&read(&spec_dir().join(name))).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// A document with these methods and components.
fn document(methods: &Value, components: &Value) -> Value {
    json!({
        "openrpc": "1.3.2",
        "info": { "title": "Test", "version": "1" },
        "methods": methods,
        "components": components
    })
}

fn parse(methods: &Value, components: &Value) -> Parsed {
    openrpc::parse(&document(methods, components).to_string()).unwrap_or_else(|error| panic!("{error}"))
}

/// The error of an invalid document, as text with the JSON Pointer.
fn error(methods: &Value) -> String {
    match openrpc::parse(&document(methods, &json!({})).to_string()).expect_err("the document is invalid") {
        error @ CodegenError::InvalidSpec { .. } => error.to_string(),
        other => panic!("expected an invalid spec, got {other}"),
    }
}

fn found(parsed: &Parsed) -> Vec<(DiagnosticKind, &str)> {
    parsed
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.kind, diagnostic.pointer.as_str()))
        .collect()
}

/// Fail with the diagnostics if there are any.
fn assert_clean(parsed: &Parsed) {
    assert_eq!(found(parsed), Vec::<(DiagnosticKind, &str)>::new());
}

fn operation<'a>(api: &'a Api, name: &str) -> &'a Operation {
    api.operations
        .iter()
        .find(|operation| operation.id == name)
        .unwrap_or_else(|| panic!("no operation {name}"))
}

fn text(name: &str) -> Value {
    json!({ "name": name, "schema": { "type": "string" } })
}

fn required(name: &str) -> Value {
    json!({ "name": name, "required": true, "schema": { "type": "string" } })
}

#[test]
fn every_spec_matches_its_snapshot() {
    let specs = file_names(&spec_dir());
    assert!(specs.contains(USER_SERVICE), "{specs:?}");
    let update = std::env::var_os(UPDATE_VARIABLE).is_some();
    if update {
        fs::create_dir_all(snapshot_dir()).expect("the snapshot directory");
    }
    let mut stale = Vec::new();
    for name in &specs {
        let mut actual = serde_json::to_string_pretty(&parse_file(name)).expect("the representation serialises");
        actual.push('\n');
        let path = snapshot_dir().join(format!("{name}.ir.json"));
        if update {
            fs::write(&path, &actual).expect("write snapshot");
        } else if !path.exists() {
            stale.push(format!("{name}: no snapshot"));
        } else if read(&path) != actual {
            let expected = read(&path);
            let line = expected
                .lines()
                .zip(actual.lines())
                .position(|(expected, found)| expected != found);
            stale.push(format!("{name}: differs from line {:?}", line.map(|line| line + 1)));
        }
    }
    assert!(stale.is_empty(), "stale snapshots:\n{}", stale.join("\n"));
    let expected: BTreeSet<_> = specs.iter().map(|name| format!("{name}.ir.json")).collect();
    assert_eq!(file_names(&snapshot_dir()), expected);
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Everything `spec` declares that `api` lacks. Reads only documents without references outside
/// schemas.
fn missing_from_ir(spec: &Value, api: &Api) -> Vec<String> {
    let mut missing = Vec::new();
    for method in items(&spec["methods"]) {
        let name = method["name"].as_str().expect("a method name");
        let Some(found) = api.operations.iter().find(|operation| operation.id == name) else {
            missing.push(format!("method {name}"));
            continue;
        };
        let declared: Vec<_> = items(&method["params"]).map(|param| param["name"].as_str()).collect();
        let present: Vec<_> = found
            .parameters
            .iter()
            .map(|parameter| Some(parameter.name.as_str()))
            .collect();
        if declared != present {
            missing.push(format!("params of {name}"));
        }
        let has = |condition: &ResponseCondition| found.responses.iter().any(|found| found.condition == *condition);
        if let Some(result) = method["result"]["name"].as_str()
            && !has(&ResponseCondition::RpcResult {
                name: result.to_owned(),
            })
        {
            missing.push(format!("result of {name}"));
        }
        for declared in items(&method["errors"]) {
            let code = declared["code"].as_i64().expect("an error code");
            let message = declared["message"].as_str().expect("an error message").to_owned();
            if !has(&ResponseCondition::RpcError { code, message }) {
                missing.push(format!("error {code} of {name}"));
            }
        }
    }
    for name in spec["components"]["schemas"]
        .as_object()
        .into_iter()
        .flat_map(serde_json::Map::keys)
    {
        if !api.types.contains_key(name) {
            missing.push(format!("schema {name}"));
        }
    }
    missing
}

#[test]
fn every_method_parameter_result_and_error_is_in_the_ir() {
    for name in file_names(&spec_dir()) {
        let spec: Value = serde_json::from_str(&read(&spec_dir().join(&name))).expect("JSON");
        assert!(items(&spec["methods"]).count() > 0, "{name} declares no methods");
        let parsed = parse_file(&name);
        assert_eq!(parsed.api.source.format, SpecFormat::OpenRpc);
        assert_eq!(missing_from_ir(&spec, &parsed.api), Vec::<String>::new(), "{name}");
        assert_clean(&parsed);
    }
}

/// The check above must notice a front end that drops something.
#[test]
fn a_dropped_construct_is_reported() {
    let spec: Value = serde_json::from_str(&read(&spec_dir().join(USER_SERVICE))).expect("JSON");
    let mut api = parse_file(USER_SERVICE).api;
    api.operations.retain(|operation| operation.id != "users.list");
    api.types.shift_remove("User");
    for operation in &mut api.operations {
        if operation.id == "users.getById" {
            operation.parameters.clear();
            operation.responses.clear();
        }
    }
    assert_eq!(
        missing_from_ir(&spec, &api),
        [
            "method users.list",
            "params of users.getById",
            "result of users.getById",
            "error -32001 of users.getById",
            "schema User"
        ]
    );
}

#[test]
fn a_method_becomes_an_operation_with_a_json_rpc_binding() {
    let parsed = parse(
        &json!([{
            "name": "users.get",
            "summary": "Read a user",
            "deprecated": true,
            "paramStructure": "by-name",
            "tags": [{ "name": "users", "description": "All about users" }],
            "servers": [{ "name": "internal", "url": "https://internal.example", "summary": "Inside" }],
            "params": [required("id"), { "name": "fields", "schema": { "type": "array", "items": { "type": "string" } } }],
            "result": { "name": "user", "description": "The user", "schema": {
                "type": "object", "properties": { "id": { "type": "string" } }
            } },
            "errors": [{ "code": -32001, "message": "No such user", "data": { "id": "u1" } }],
            "examples": [{
                "name": "one",
                "params": [{ "name": "id", "value": "u1" }],
                "result": { "name": "user", "value": { "id": "u1" } }
            }]
        }]),
        &json!({}),
    );
    assert_clean(&parsed);
    let method = operation(&parsed.api, "users.get");
    assert_eq!(
        method.binding,
        OperationBinding::JsonRpc {
            method: "users.get".to_owned(),
            params: ParamsStructure::ByName
        }
    );
    assert!(method.declared_id && method.docs.deprecated);
    assert_eq!(method.docs.summary.as_deref(), Some("Read a user"));
    assert_eq!(method.servers[0].description.as_deref(), Some("Inside"));
    assert_eq!(method.tags, ["users"]);
    assert_eq!(parsed.api.tags[0].docs.description.as_deref(), Some("All about users"));

    let [id, fields] = method.parameters.as_slice() else {
        panic!("expected two parameters: {:?}", method.parameters);
    };
    assert_eq!((id.name.as_str(), id.required), ("id", true));
    assert_eq!((fields.name.as_str(), fields.required), ("fields", false));
    assert_eq!(id.location, ParameterLocation::RpcParams);
    assert_eq!(id.docs.examples, [json!("u1")]);
    assert_eq!(fields.docs.examples, Vec::<Value>::new());

    let [result, failure] = method.responses.as_slice() else {
        panic!("expected a result and an error: {:?}", method.responses);
    };
    assert_eq!(
        result.condition,
        ResponseCondition::RpcResult {
            name: "user".to_owned()
        }
    );
    assert_eq!(result.description.as_deref(), Some("The user"));
    assert_eq!(result.content[0].content_type, "application/json");
    assert_eq!(
        result.content[0].schema.as_ref().and_then(Schema::type_name),
        Some("UsersGetResult")
    );
    assert_eq!(result.content[0].docs.examples, [json!({ "id": "u1" })]);
    assert_eq!(
        failure.condition,
        ResponseCondition::RpcError {
            code: -32001,
            message: "No such user".to_owned()
        }
    );
    assert_eq!(failure.content[0].docs.examples, [json!({ "id": "u1" })]);
}

#[test]
fn a_method_without_a_result_is_a_notification() {
    let parsed = parse(&json!([{ "name": "ping", "params": [] }]), &json!({}));
    assert!(operation(&parsed.api, "ping").responses.is_empty());
    assert_clean(&parsed);
}

#[test]
fn the_params_structure_defaults_to_either() {
    for (declared, expected) in [
        (None, ParamsStructure::Either),
        (Some("either"), ParamsStructure::Either),
        (Some("by-position"), ParamsStructure::ByPosition),
    ] {
        let mut method = json!({ "name": "m", "params": [] });
        if let Some(declared) = declared {
            method["paramStructure"] = json!(declared);
        }
        let parsed = parse(&json!([method]), &json!({}));
        assert!(
            matches!(parsed.api.operations[0].binding, OperationBinding::JsonRpc { params, .. } if params == expected),
            "{declared:?}"
        );
    }
    assert!(
        error(&json!([{ "name": "m", "params": [], "paramStructure": "by-luck" }]))
            .contains("#/methods/0/paramStructure")
    );
}

#[test]
fn references_to_every_kind_of_component_are_followed() {
    let method = json!({
        "tags": [{ "$ref": "#/components/tags/Users" }],
        "params": [{ "$ref": "#/components/contentDescriptors/UserFilter" }],
        "result": { "$ref": "#/components/contentDescriptors/Found" },
        "errors": [{ "$ref": "#/components/errors/Missing" }],
        "examples": [{ "$ref": "#/components/examplePairings/One" }]
    });
    let with_name = |name: &str| {
        let mut method = method.clone();
        method["name"] = json!(name);
        method
    };
    let parsed = parse(
        &json!([with_name("a"), with_name("b")]),
        &json!({
            "tags": { "Users": { "name": "users" } },
            "contentDescriptors": {
                "UserFilter": { "name": "filter", "required": true, "schema": {
                    "type": "object", "properties": { "name": { "type": "string" } }
                } },
                "Found": { "name": "found", "schema": { "$ref": "#/components/schemas/User" } }
            },
            "schemas": { "User": { "type": "object", "properties": { "id": { "type": "string" } } } },
            "errors": { "Missing": { "code": 1, "message": "Missing" } },
            "examplePairings": { "One": { "name": "one", "params": [{ "$ref": "#/components/examples/Filter" }] } },
            "examples": { "Filter": { "name": "any name", "value": { "name": "Ada" } } }
        }),
    );
    assert_clean(&parsed);
    // A shared descriptor defines its types once, with the name of the component.
    assert_eq!(parsed.api.types.keys().collect::<Vec<_>>(), ["User", "UserFilter"]);
    assert_eq!(parsed.api.tags.len(), 1);
    for name in ["a", "b"] {
        let method = operation(&parsed.api, name);
        assert_eq!(method.parameters[0].schema.type_name(), Some("UserFilter"));
        // Without a matching name, the examples are in the order of the parameters.
        assert_eq!(method.parameters[0].docs.examples, [json!({ "name": "Ada" })]);
        assert_eq!(method.responses.len(), 2);
    }
}

#[test]
fn a_rule_the_representation_depends_on_is_an_error() {
    for (methods, pointer) in [
        (
            json!([{ "name": "a", "params": [] }, { "name": "a", "params": [] }]),
            "#/methods/1:",
        ),
        (json!([{ "name": "", "params": [] }]), "#/methods/0:"),
        (json!([{ "params": [] }]), "#/methods/0:"),
        (
            json!([{ "name": "a", "params": [text("x"), text("x")] }]),
            "#/methods/0/params/1:",
        ),
        (
            json!([{ "name": "a", "params": [{ "name": "x" }] }]),
            "#/methods/0/params/0:",
        ),
        (
            json!([{ "name": "a", "params": [{ "$ref": "#/components/contentDescriptors/X" }] }]),
            "#/methods/0/params/0:",
        ),
        (
            json!([{ "name": "a", "params": [], "errors": [{ "code": 1.5, "message": "x" }] }]),
            "#/methods/0/errors/0/code:",
        ),
    ] {
        let error = error(&methods);
        assert!(error.contains(pointer), "`{pointer}` is not in `{error}`");
    }
}

#[test]
fn only_version_1_3_is_read() {
    let mut document = document(&json!([]), &json!({}));
    for (version, supported) in [
        ("1.3.0", true),
        ("1.3", true),
        ("1.30.0", false),
        ("1.2.6", false),
        ("2.0.0", false),
    ] {
        document["openrpc"] = json!(version);
        match openrpc::parse(&document.to_string()) {
            Ok(parsed) => assert!(supported && parsed.api.source.version == version, "{version}"),
            Err(CodegenError::UnsupportedSpecVersion(found)) => {
                assert!(!supported && found == format!("OpenRPC {version}"), "{version}");
            }
            Err(error) => panic!("{version}: {error}"),
        }
    }
}

#[test]
fn what_the_representation_lacks_is_reported() {
    let parsed = parse(
        &json!([
            { "name": "rpc.discover", "params": [] },
            {
                "name": "a",
                "params": [text("first"), required("second")],
                "links": [],
                "examples": [{ "name": "e", "params": [
                    { "name": "first", "value": "x" },
                    { "name": "third", "value": "y" },
                    { "name": "second", "externalValue": "https://example.com/value" }
                ] }]
            },
            { "name": "b", "params": [{ "$ref": "https://example.com/param.json" }], "result": text("r") },
            { "name": "c", "params": [], "result": { "$ref": "https://example.com/result.json" } },
            { "name": "d", "params": [], "result": { "name": "pair", "schema": {
                "type": "array", "items": [{ "type": "string" }, { "type": "integer" }]
            } } }
        ]),
        &json!({}),
    );
    assert_eq!(
        found(&parsed),
        [
            (DiagnosticKind::Unsupported, "/methods/0"),
            (DiagnosticKind::Unsupported, "/methods/1/links"),
            (DiagnosticKind::Conflict, "/methods/1"),
            (
                DiagnosticKind::Unsupported,
                "/methods/1/examples/0/params/2/externalValue"
            ),
            (DiagnosticKind::Conflict, "/methods/1/examples/0/params/1"),
            (DiagnosticKind::ExternalReference, "/methods/2/params/0"),
            (DiagnosticKind::Unsupported, "/methods/2"),
            (DiagnosticKind::ExternalReference, "/methods/3/result"),
            (DiagnosticKind::Unsupported, "/methods/4/result/schema/items"),
        ]
    );
    let names: Vec<_> = parsed
        .api
        .operations
        .iter()
        .map(|operation| operation.id.as_str())
        .collect();
    assert_eq!(names, ["a", "c", "d"]);
    // The method still has a result, so it is not mistaken for a notification.
    let result = &operation(&parsed.api, "c").responses[0];
    assert_eq!(
        result.content[0].schema.as_ref().map(|schema| &schema.ty),
        Some(&Type::Any)
    );
}

#[test]
fn schemas_are_json_schema_draft_7() {
    let parsed = parse(
        &json!([]),
        &json!({ "schemas": { "T": { "type": "object", "properties": {
            "constant": { "const": "x" },
            "nullable": { "type": ["string", "null"], "examples": ["a"] },
            "bounded": { "type": "integer", "exclusiveMinimum": 0 },
            "anything": true
        } } } }),
    );
    assert_clean(&parsed);
    let Shape::Struct { fields, .. } = &parsed.api.types["T"].shape else {
        panic!("T is not a struct");
    };
    assert_eq!(fields.len(), 4);

    let foreign = parse(
        &json!([]),
        &json!({ "schemas": {
            "Old": { "type": "string", "nullable": true },
            "Next": { "type": "object", "properties": {
                "old": { "$ref": "#/components/schemas/Old", "description": "ignored in draft 7" }
            } }
        } }),
    );
    assert_eq!(
        found(&foreign),
        [
            (DiagnosticKind::VersionMismatch, "/components/schemas/Old/nullable"),
            (
                DiagnosticKind::VersionMismatch,
                "/components/schemas/Next/properties/old"
            ),
        ]
    );
    assert_eq!(
        foreign.diagnostics[1].message,
        "JSON Schema draft 7 ignores keywords next to `$ref`; they were applied anyway"
    );
}

#[test]
fn an_http_back_end_reports_the_methods_it_leaves_out() {
    let parsed = parse(&json!([{ "name": "ping", "params": [] }]), &json!({}));
    let generated = Backend::Rust.generate(parsed).expect("the template renders");
    let diagnostics: Vec<_> = generated.diagnostics.iter().map(ToString::to_string).collect();
    assert_eq!(diagnostics, ["#/methods/0: no code is generated for JSON-RPC methods"]);
}
