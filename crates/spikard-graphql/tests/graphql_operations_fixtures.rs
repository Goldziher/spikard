//! Runs every case of `fixtures/graphql_operations.json` against the built-in server's router.

use std::path::Path;
use std::sync::Arc;

use axum::http::Method as HttpMethod;
use serde_json::{Value, json};
use spikard_graphql::{DynamicGraphQLHandler, DynamicSchemaConfig, build_dynamic_schema};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::testing::TestClient;
use spikard_http::{Route, ServerConfig};

const WILDCARD: &str = "<<present>>";

/// Number of cases in the fixture file. Change it together with the file.
const EXPECTED_CASES: usize = 17;

/// Schema configuration of a fixture. Settings a fixture leaves out keep the defaults.
fn schema_config(graphql: &Value) -> DynamicSchemaConfig {
    let mut config = json!({});
    for (key, setting) in [
        ("introspection", "introspection_enabled"),
        ("max_complexity", "max_complexity"),
        ("max_depth", "max_depth"),
        ("field_errors", "field_errors"),
    ] {
        if let Some(value) = graphql.get(key) {
            config[setting] = value.clone();
        }
    }
    serde_json::from_value(config).expect("fixture graphql settings are valid")
}

fn client_for(id: &str, handler: &Value) -> TestClient {
    let graphql = &handler["middleware"]["graphql"];
    let sdl = graphql["schema"]
        .as_str()
        .unwrap_or_else(|| panic!("{id}: fixture has no schema"));
    let schema = build_dynamic_schema(sdl, graphql["response_data"].clone(), &schema_config(graphql))
        .unwrap_or_else(|error| panic!("{id}: {error}"));
    let route = Route {
        method: handler["method"]
            .as_str()
            .and_then(|method| method.parse().ok())
            .expect("route method"),
        path: handler["route"].as_str().expect("route path").to_string(),
        handler_name: id.to_string(),
        ..Default::default()
    };
    let router = build_router_with_handlers_and_config(
        vec![(route, Arc::new(DynamicGraphQLHandler::new(schema)))],
        ServerConfig::default(),
        Vec::new(),
    )
    .expect("router builds");
    TestClient::from_router(router).expect("test client builds")
}

/// Replace the errors that a fixture matches with the wildcard, so the comparison skips them.
fn normalize_errors(id: &str, expected: &Value, actual: &mut Value) {
    let actual = actual.get_mut("errors").and_then(Value::as_array_mut);
    let (Some(expected), Some(actual)) = (expected["errors"].as_array(), actual) else {
        return;
    };
    for (expected, actual) in expected.iter().zip(actual) {
        if expected["message"] == WILDCARD {
            let message = actual["message"].as_str().unwrap_or_default();
            assert!(!message.is_empty(), "{id}: error has no message");
            *actual = expected.clone();
        }
    }
}

#[tokio::test]
async fn every_graphql_operations_fixture_passes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/graphql_operations.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let fixtures: Vec<Value> = serde_json::from_str(&text).expect("fixture file is a JSON array");

    let mut executed = 0_usize;
    for fixture in &fixtures {
        let id = fixture["id"].as_str().expect("fixture id");
        let (request, expected) = (&fixture["http"]["request"], &fixture["http"]["expected_response"]);

        let method = HttpMethod::from_bytes(request["method"].as_str().expect("request method").as_bytes())
            .expect("request method is an HTTP method");
        let (payload, headers) = request.get("body").map_or_else(Default::default, |body| {
            let content_type = ("content-type".to_string(), "application/json".to_string());
            (body.to_string(), vec![content_type])
        });
        let response = client_for(id, &fixture["http"]["handler"])
            .request_raw(
                method,
                request["path"].as_str().expect("request path"),
                payload.into(),
                None,
                Some(headers),
            )
            .await
            .unwrap_or_else(|error| panic!("{id}: {error}"));

        assert_eq!(json!(response.status), expected["status_code"], "{id}");
        let mut body: Value = response.json().unwrap_or_else(|error| panic!("{id}: {error}"));
        normalize_errors(id, &expected["body"], &mut body);
        assert_eq!(body, expected["body"], "{id}");
        executed += 1;
    }

    assert_eq!(executed, EXPECTED_CASES);
}
