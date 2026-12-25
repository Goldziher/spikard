//! Runs every case of `fixtures/graphql_operations.json` against the built-in server's router.

use std::path::Path;
use std::sync::Arc;

use axum::http::Method as HttpMethod;
use serde_json::{Value, json};
use spikard_graphql::{DynamicGraphQLHandler, DynamicSchemaConfig, build_dynamic_schema};
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::testing::TestClient;
use spikard_http::{Method, Route, ServerConfig};

const WILDCARD: &str = "<<present>>";

/// Schema configuration of a fixture.
///
/// Fixtures without an `introspection` key allow introspection. Limits a fixture leaves out keep
/// the defaults.
fn schema_config(graphql: &Value) -> DynamicSchemaConfig {
    let mut config = json!({
        "introspection_enabled": graphql.get("introspection").cloned().unwrap_or(json!(true)),
    });
    for key in ["max_complexity", "max_depth", "field_errors"] {
        if let Some(value) = graphql.get(key) {
            config[key] = value.clone();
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
        method: Method::Post,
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

/// Drop what a fixture does not specify: errors matched by the wildcard, and error codes.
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
        } else if expected.get("extensions").is_none()
            && let Some(extensions) = actual.as_object_mut().and_then(|error| error.remove("extensions"))
        {
            assert!(extensions["code"].is_string(), "{id}: extensions without a code");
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

        let response = client_for(id, &fixture["http"]["handler"])
            .request_raw(
                HttpMethod::POST,
                request["path"].as_str().expect("request path"),
                request["body"].to_string().into(),
                None,
                Some(vec![("content-type".to_string(), "application/json".to_string())]),
            )
            .await
            .unwrap_or_else(|error| panic!("{id}: {error}"));

        assert_eq!(json!(response.status), expected["status_code"], "{id}");
        let mut body: Value = response.json().unwrap_or_else(|error| panic!("{id}: {error}"));
        normalize_errors(id, &expected["body"], &mut body);
        assert_eq!(body, expected["body"], "{id}");
        println!("graphql_operations: {id} ok");
        executed += 1;
    }

    println!("graphql_operations: executed {executed} fixtures");
    assert!(executed > 0, "no graphql_operations fixtures were executed");
}
