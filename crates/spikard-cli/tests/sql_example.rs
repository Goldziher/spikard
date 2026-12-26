//! The query that the README shows must generate the route the README describes.

use serde_json::{Value, json};
use spikard_core::{Route, RouteMetadata, SchemaRegistry};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn the_readme_query_generates_its_route() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sql/get-user");
    let workdir = tempdir().expect("temp dir");
    for name in ["get_user.sql", "schema.sql"] {
        std::fs::copy(example.join(name), workdir.path().join(name)).expect("copy the example");
    }

    let result = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(workdir.path())
        .args(["generate", "sql", "get_user.sql", "--schema", "schema.sql"])
        .args(["--output", "out", "--lang", "python"])
        .output()
        .expect("spikard should start");

    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let spec = std::fs::read_to_string(workdir.path().join("out/openapi.json")).expect("OpenAPI document");
    let spec: Value = serde_json::from_str(&spec).expect("JSON");
    let operation = &spec["paths"]["/users/{id}"]["get"];
    assert_eq!(operation["operationId"], "GetUser");
    assert_eq!(operation["security"], json!([{ "bearerJWT": [] }]));
    let handlers = std::fs::read_to_string(workdir.path().join("out/handlers.json")).expect("route list");
    let handlers: Value = serde_json::from_str(&handlers).expect("JSON");
    assert_eq!(handlers.as_array().map(Vec::len), Some(1));
    assert_eq!(handlers[0]["path"], "/users/{id}");
}

#[test]
fn a_header_parameter_is_in_the_routes_and_the_spec() {
    let workdir = tempdir().expect("temp dir");
    let schema =
        "CREATE TABLE users (id BIGINT PRIMARY KEY, x_tenant TEXT NOT NULL, trace INT NOT NULL, name TEXT NOT NULL);";
    let query = "-- @name GetUser\n-- @returns :one\n-- @http GET /users/{id}\n\
                 -- @http_param x_tenant header\n-- @http_param trace header\n-- @optional trace\n\
                 SELECT id FROM users WHERE id = $1 AND x_tenant = $2 AND trace = $3 AND name = $4;\n";
    std::fs::write(workdir.path().join("schema.sql"), schema).expect("schema");
    std::fs::write(workdir.path().join("get_user.sql"), query).expect("query");

    let result = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(workdir.path())
        .args(["generate", "sql", "get_user.sql", "--schema", "schema.sql"])
        .args(["--output", "out", "--lang", "python"])
        .output()
        .expect("spikard should start");
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let read = |name: &str| -> Value {
        let text = std::fs::read_to_string(workdir.path().join("out").join(name)).expect(name);
        serde_json::from_str(&text).expect("JSON")
    };

    let spec = read("openapi.json");
    let parameters = spec["paths"]["/users/{id}"]["get"]["parameters"]
        .as_array()
        .expect("parameters");
    for (name, required) in [("x-tenant", true), ("trace", false)] {
        let parameter = parameters
            .iter()
            .find(|parameter| parameter["name"] == name)
            .unwrap_or_else(|| panic!("no parameter {name}: {parameters:?}"));
        assert_eq!(parameter["in"], "header");
        assert_eq!(parameter["required"], required);
        assert_eq!(parameter["schema"]["type"], if required { "string" } else { "integer" });
    }

    let mut handlers = read("handlers.json");
    let properties = &handlers[0]["parameter_schema"]["properties"];
    assert_eq!(properties["x_tenant"], json!({ "type": "string", "source": "header" }));

    // The runtime takes the header parameters from the request headers.
    let metadata: RouteMetadata = serde_json::from_value(handlers[0].take()).expect("route metadata");
    let route = Route::from_metadata(metadata, &SchemaRegistry::new()).expect("route");
    let validator = route.parameter_validator.expect("parameter validator");
    let path = HashMap::from([("id".to_string(), "7".to_string())]);
    let query_values = json!({ "name": "ann" });
    let raw_query = HashMap::from([("name".to_string(), vec!["ann".to_string()])]);
    let headers = HashMap::from([
        ("x-tenant".to_string(), "acme".to_string()),
        ("trace".to_string(), "5".to_string()),
    ]);
    let parameters = validator
        .validate_and_extract(&query_values, &raw_query, &path, &headers, &HashMap::new())
        .expect("valid request");
    assert_eq!(parameters["x_tenant"], "acme");
    assert_eq!(parameters["trace"], 5);
    validator
        .validate_and_extract(&query_values, &raw_query, &path, &HashMap::new(), &HashMap::new())
        .expect_err("the tenant header is required");
}
